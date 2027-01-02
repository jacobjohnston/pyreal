//! Not a claim: an instrument that draws the options window, every tab scrolled from top to bottom
//! and every dropdown list opened, with the interface's own art, into PNG files for a person to
//! look at.
//!
//! - `PYREAL_UI_SHOTS`: the folder the pictures go to (the test does nothing without it).
//! - `PYREAL_UI_UNPORTED=0`: the RynthSuite pictures leave out what isn't ported, as a stable
//!   release does.
//! - `PYREAL_UI_SET`: preferences set first, `name=value` with `;` between (`true`, `false`, an
//!   integer or a number).
//! - `PYREAL_UI_TABS`: a comma list of the tab indices to draw (default all of them).
//! - `PYREAL_UI_MENUS`: more dropdowns to open, by caption, `;` between.
//! - `PYREAL_UI_LIST`: when set, prints every control's caption on each picture's page.
//! - `PYREAL_UI_WINDOW`: the window the Resolution row reads, `<w>x<h>/<usable w>x<usable h>`,
//!   with `/full` for full screen (default: the host says nothing).

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

// The window tests' helpers, under a name the seam check does not read as the system's API.
use super::windows as panes;

use pyreal_client_contract::options::fidelity::Availability;
use pyreal_client_contract::options::sheet::{self, PageId, Value};
use pyreal_client_contract::options::store;
use pyreal_client_contract::view::PrefValue;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::DrawList;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::HorizonUi;

use crate::Harness;

/// The window's size.
const W: usize = 1920;
const H: usize = 1080;

/// The dropdowns of this interface's own that the options sheet doesn't list.
const OWN_MENUS: [&str; 7] = [
    "Interface Scale",
    "Cursor Size",
    "Color Scheme",
    "Status Bar Style",
    "Party List Size",
    "Selection Highlight",
    "Resolution",
];

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_every_options_tab_and_dropdown_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    for item in std::env::var("PYREAL_UI_SET")
        .unwrap_or_default()
        .split(';')
    {
        let Some((name, v)) = item.split_once('=') else {
            continue;
        };
        let v = v.trim();
        let value = match v {
            "true" => PrefValue::Bool(true),
            "false" => PrefValue::Bool(false),
            _ => v.parse::<i32>().map_or_else(
                |_| PrefValue::Float(v.parse::<f32>().expect("a preference's value")),
                PrefValue::Int,
            ),
        };
        let _ = store::set_value(name.trim(), value);
    }
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        hifi: Availability {
            built: true,
            widened: true,
            supported: true,
            rays: Some(true),
            active: true,
            ..Availability::default()
        },
        window_sizes: std::env::var("PYREAL_UI_WINDOW").ok().map(|v| {
            let size = |t: &str| {
                let (w, h) = t.split_once('x').expect("<w>x<h>");
                (w.parse().expect("a width"), h.parse().expect("a height"))
            };
            let mut parts = v.split('/');
            pyreal_client_contract::resolution::WindowSizes {
                size: size(parts.next().unwrap_or_default()),
                usable: parts.next().map(size),
                full_screen: parts.next() == Some("full"),
            }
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
        screen: (W as f32, H as f32),
    };
    let extra: Vec<String> = std::env::var("PYREAL_UI_MENUS")
        .unwrap_or_default()
        .split(';')
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty())
        .collect();
    let menus: Vec<&str> = sheet::rows_for(PageId::Client)
        .filter(|r| matches!(r.value, Value::Menu(_)))
        .map(|r| r.caption)
        .chain(OWN_MENUS)
        .chain(extra.iter().map(String::as_str))
        .collect();
    // `PYREAL_UI_CHARACTER_DATS`: the data files the Character tab's captions are read from.
    if let Some(dats) = std::env::var_os("PYREAL_UI_CHARACTER_DATS") {
        let store = pyreal_dat::RetailDatStore::open_dir(Path::new(&dats)).expect("the data files");
        h.ui.windows.character_options = pyreal_horizon::state::character_options(
            &store,
            &mut pyreal_horizon::strings::Strings::default(),
        );
    }
    h.frame(&state);
    // `PYREAL_UI_AWARENESS`: the radar's settings, as `key=word;...` in the settings file's words.
    for item in std::env::var("PYREAL_UI_AWARENESS")
        .unwrap_or_default()
        .split(';')
    {
        if let Some((key, word)) = item.split_once('=') {
            h.ui.options.awareness.set(key.trim(), word);
        }
    }
    h.ui.windows.options_page.awareness = h.ui.options.awareness;
    h.ui.windows.open(WindowId::Options, 0.0);
    let tabs = h.ui.windows.options_page.scroll.len();
    let wanted: Vec<usize> = std::env::var("PYREAL_UI_TABS").map_or_else(
        |_| (0..tabs).collect(),
        |s| s.split(',').filter_map(|t| t.trim().parse().ok()).collect(),
    );
    let mut opened = Vec::new();
    for tab in wanted {
        h.ui.windows.options_page.tab = tab;
        h.ui.windows.options_page.scroll[tab] = 0.0;
        settle(&mut h, &state);
        let mut last = f32::NEG_INFINITY;
        for step in 0..16 {
            let scroll = h.ui.windows.options_page.scroll[tab];
            if scroll <= last {
                break;
            }
            last = scroll;
            write(&dir.join(format!("tab{tab}-{step:02}.png")), &h, &art);
            if std::env::var_os("PYREAL_UI_LIST").is_some() {
                let names: Vec<&str> =
                    h.ui.windows
                        .options_page
                        .controls
                        .iter()
                        .map(|(c, _)| c.as_str())
                        .collect();
                println!("tab{tab}-{step:02}: {}", names.join(" | "));
            }
            let Some(list) = h.ui.windows.options_page.control("list") else {
                break;
            };
            for caption in &menus {
                if opened.contains(caption) {
                    continue;
                }
                let Some(r) = h.ui.windows.options_page.control(caption) else {
                    continue;
                };
                if r.y < list.y || r.bottom() > list.bottom() {
                    continue;
                }
                h.move_to(r.x + 10.0, r.y + r.h / 2.0);
                h.press();
                h.frame(&state);
                h.release();
                h.frame(&state);
                if h.ui.windows.options_page.menu.is_some() {
                    let name: String = caption
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                        .collect();
                    write(&dir.join(format!("tab{tab}-menu-{name}.png")), &h, &art);
                    opened.push(caption);
                }
                h.ui.windows.options_page.menu = None;
                h.move_to(0.0, 0.0);
                h.frame(&state);
            }
            h.ui.windows.options_page.scroll[tab] = scroll + list.h * 0.85;
            settle(&mut h, &state);
        }
        // The Chat page's tabs, each chosen in its list.
        if tab == 1 {
            // The third tab in a window of its own, as the list shows it.
            h.ui.hud.log.tabs.move_to(3, None);
            for id in 1..=5 {
                h.ui.windows.options_page.chat_tab = Some(id);
                h.ui.windows.options_page.scroll[tab] = 0.0;
                settle(&mut h, &state);
                write(&dir.join(format!("tab1-chat-tab-{id}.png")), &h, &art);
            }
            h.ui.windows.options_page.chat_tab = None;
            // The rules, the second chosen.
            use pyreal_horizon::chat_rules::{Colouring, Find, Rule, Swatch, Then};
            let mut rules = pyreal_horizon::chat_rules::ChatRules::default();
            for (_, r) in pyreal_horizon::chat_rules::common().into_iter().take(2) {
                rules.add(r);
            }
            rules.add(Rule {
                find: Find::StartsWith,
                text: "You obtain".into(),
                within: Some("Gameplay".into()),
                then: Then::MoveTo,
                tab: Some(2),
                colouring: Colouring::WholeLine,
                swatch: Swatch::Green,
                ..Rule::new(0)
            });
            h.ui.options.chat_rules = rules;
            h.ui.windows.options_page.chat_rules_open = true;
            h.ui.windows.options_page.chat_rule = Some(3);
            h.ui.windows.options_page.chat_rule_try = "You obtain 30 iron.".into();
            settle(&mut h, &state);
            write(&dir.join("tab1-chat-rules.png"), &h, &art);
            h.ui.windows.options_page.chat_rules_open = false;
        }
    }
    // `PYREAL_UI_ROW`: the Interface tab with the row so captioned at the list's top.
    if let Ok(caption) = std::env::var("PYREAL_UI_ROW") {
        let at = pyreal_horizon::ui::panels::options::tab::INTERFACE;
        h.ui.windows.options_page.tab = at;
        h.ui.windows.options_page.scroll[at] = 0.0;
        settle(&mut h, &state);
        for _ in 0..2000 {
            let page = &h.ui.windows.options_page;
            match (page.control("list"), page.control(&caption)) {
                (Some(list), Some(r)) if r.y <= list.y + 4.0 => break,
                _ => {}
            }
            h.ui.windows.options_page.scroll[at] += 2.0;
            h.frame(&state);
        }
        settle(&mut h, &state);
        write(&dir.join("interface-row.png"), &h, &art);
    }
    // The window as a map's Markers button opens it.
    h.ui.windows.options_page.tab = pyreal_horizon::ui::panels::options::tab::CHARACTER;
    h.frame(&state);
    h.ui.windows.show_marker_options(0.0);
    settle(&mut h, &state);
    write(&dir.join("interface-markers.png"), &h, &art);
    // And with Marker Visibility set to Custom, its boxes listed.
    h.ui.options.awareness.marker_visibility =
        Some(pyreal_horizon::ui::awareness::MarkerVisibility::Custom);
    h.ui.windows.options_page.tab = pyreal_horizon::ui::panels::options::tab::CHARACTER;
    h.frame(&state);
    h.ui.windows.show_marker_options(0.0);
    settle(&mut h, &state);
    write(&dir.join("interface-markers-custom.png"), &h, &art);
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_cross_hotbars_with_each_pad_family_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (name, family) in [
        ("xbox", pyreal_input::pad::PadFamily::Xbox),
        ("playstation", pyreal_input::pad::PadFamily::PlayStation),
    ] {
        let h = crate::hud::cross::marked(family, 30);
        write(&dir.join(format!("pad-{name}.png")), &h, &h.ui.art);
        let low = pyreal_horizon::draw::Rect::new(560.0, 700.0, 800.0, 380.0);
        write_part(
            &dir.join(format!("pad-{name}-bars.png")),
            &h,
            &h.ui.art,
            Some(low),
        );
    }
}

/// Explore mode's panel with the pointer on Copy Report, the panel just after a copy, and the map
/// open there with a waypoint set in the world first, into `<PYREAL_UI_SHOTS>/explore-*.png`.
/// `PYREAL_UI_BACKDROP` puts a capture of the world under them.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_explore_mode_s_panel_and_map_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut h = Harness::with_built_in_art();
    // Started from the world list, as a player starts it: its way out goes back there.
    h.ui.front_door = Some(Default::default());
    let art = Arc::clone(&h.ui.art);
    let world = GameState {
        in_world: true,
        name: "Tester".into(),
        here: Some((42.1, 33.6)),
        ..GameState::default()
    };
    h.frame(&world);
    h.ui.windows
        .waypoints
        .set(pyreal_horizon::ui::waypoint::Waypoint {
            ns: 42.3,
            ew: 33.3,
            name: Some("The well".into()),
        });
    h.frame(&world);
    let view = pyreal_client_runtime::explore::ExploreView {
        coordinates: Some("42.1N, 33.6E".into()),
        height: 23.0,
        speed: 25.0,
        time: 0.47,
        time_name: "Morntide-and-Half".into(),
        map_at: Some((42.1, 33.6)),
        ..Default::default()
    };
    let mut state = GameState {
        coords: view.map_at,
        here: Some((42.1, 33.6)),
        explore: Some(view),
        ..GameState::default()
    };
    // The pointer on Copy Report, at the foot of the panel on the left.
    h.move_to(120.0, h.screen.1 - 56.0);
    settle(&mut h, &state);
    write(&dir.join("explore-copy-report-hover.png"), &h, &art);
    // Just after a copy, the pointer away.
    h.move_to(1000.0, 500.0);
    if let Some(v) = state.explore.as_mut() {
        v.copied = Some(pyreal_client_model::cmd::report::copied(0, 0));
    }
    settle(&mut h, &state);
    write(&dir.join("explore-copied.png"), &h, &art);
    // The map, the world's waypoint nowhere on it.
    h.ui.windows.open(WindowId::Map, 0.0);
    settle(&mut h, &state);
    write(&dir.join("explore-map.png"), &h, &art);
}

/// The Clients window with its Pop Out pip in the game's window, and panels popped out on their
/// own windows with Dock, into `<PYREAL_UI_SHOTS>/popout-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_popped_out_panels_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let state = panes::popout::in_world();
    let mut h = panes::popout::settings_open(true);
    let art = Arc::clone(&h.ui.art);
    settle(&mut h, &state);
    write(&dir.join("popout-docked.png"), &h, &art);
    let game = h.screen;
    for (id, name) in [
        (WindowId::Inventory, "inventory"),
        (WindowId::Character, "character"),
        (WindowId::Map, "map"),
        (WindowId::Options, "settings"),
        (WindowId::Actions, "spellbook"),
        (WindowId::Journal, "journal"),
    ] {
        h.screen = game;
        panes::popout::popped(&mut h, &state, id);
        for _ in 0..30 {
            panes::popout::hosted_frame(&mut h, &state);
        }
        let pane = panes::popout::pane(&mut h, id);
        let (w, ht) = pane.size;
        let list = std::mem::take(&mut pane.list);
        #[allow(clippy::cast_precision_loss)]
        let size = (w as f32, ht as f32);
        (h.screen, h.list) = (size, list);
        write(&dir.join(format!("popout-{name}.png")), &h, &art);
        h.ui.windows.close(id);
        h.ui.windows.dock(id);
    }
    // The icon at the top of the game's window and its list, a closed one among them.
    h.screen = game;
    panes::popout::popped(&mut h, &state, WindowId::Options);
    h.ui.windows.close(WindowId::Options);
    panes::popout::popped(&mut h, &state, WindowId::Character);
    panes::popout::popped(&mut h, &state, WindowId::Inventory);
    settle(&mut h, &state);
    let icon = h.ui.hud.popped_out_shown().icon.expect("the icon");
    write_part(
        &dir.join("popout-icon.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(
            icon.x - 400.0,
            0.0,
            700.0,
            300.0,
        )),
    );
    h.move_to(icon.x + icon.w / 2.0, icon.y + icon.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    settle(&mut h, &state);
    let row = h.ui.hud.popped_out_shown().rows[1].1;
    h.move_to(row.x + 40.0, row.y + row.h / 2.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("popout-list.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(
            icon.x - 400.0,
            0.0,
            700.0,
            400.0,
        )),
    );
}

/// Frames enough for the window to fade in and a scroll to land.
fn settle(h: &mut Harness, state: &GameState) {
    for _ in 0..30 {
        h.frame(state);
    }
}

/// The frame's quads composited as [`write`] does, row after row, as RGB.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn pixels(h: &Harness, art: &Art) -> Vec<[f32; 3]> {
    let (sw, sh) = (h.screen.0 as usize, h.screen.1 as usize);
    let mut px = vec![[24.0f32, 26.0, 30.0]; sw * sh];
    let mut cover = vec![0.0f32; sw * sh];
    paint(&h.list.quads, art, (sw, sh), &mut px, &mut cover);
    px
}

/// The frame's quads composited in software, nearest texels and straight alpha, as a PNG.
/// Whether the RynthSuite windows the tests and pictures draw show what isn't ported:
/// `PYREAL_UI_UNPORTED=0` leaves it out as a stable release does; otherwise it is shown, as
/// local and preview builds show it.
pub(crate) fn unported() -> pyreal_rynthai_panel::Unported {
    pyreal_rynthai_panel::Unported(std::env::var("PYREAL_UI_UNPORTED").map_or(true, |v| v != "0"))
}

pub(crate) fn write(path: &Path, h: &Harness, art: &Art) {
    write_part(path, h, art, None);
}

/// [`write`], only the part of the screen `part` covers when given.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn write_part(
    path: &Path,
    h: &Harness,
    art: &Art,
    part: Option<pyreal_horizon::draw::Rect>,
) {
    let (sw, sh) = (h.screen.0 as usize, h.screen.1 as usize);
    // `PYREAL_UI_ALPHA`: the interface alone, see-through where it draws nothing, and its grounds
    // the world is blurred under beside it (`<name>.grounds.txt`, `x y w h strength` a line), for
    // `engine-view --ui --ui-grounds`.
    let alpha = std::env::var_os("PYREAL_UI_ALPHA").is_some();
    let mut px = vec![
        if alpha {
            [0.0f32; 3]
        } else {
            [24.0f32, 26.0, 30.0]
        };
        sw * sh
    ];
    let mut cover = vec![0.0f32; sw * sh];
    // `PYREAL_UI_BACKDROP`: an RGB picture of the window's size drawn under the interface.
    if let Some(back) = std::env::var_os("PYREAL_UI_BACKDROP") {
        let file = std::fs::File::open(back).expect("the backdrop");
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .expect("a PNG backdrop");
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).expect("its pixels");
        let step = info.color_type.samples();
        for (p, c) in px.iter_mut().zip(buf.chunks(step)) {
            *p = [f32::from(c[0]), f32::from(c[1]), f32::from(c[2])];
        }
    }
    paint(&h.list.quads, art, (sw, sh), &mut px, &mut cover);
    let (x0, y0, pw, ph) = part.map_or((0, 0, sw, sh), |r| {
        let x0 = (r.x.max(0.0) as usize).min(sw);
        let y0 = (r.y.max(0.0) as usize).min(sh);
        (
            x0,
            y0,
            (r.w as usize).min(sw - x0),
            (r.h as usize).min(sh - y0),
        )
    });
    if alpha {
        let grounds: String = h
            .list
            .backdrops
            .iter()
            .map(|(r, s)| format!("{} {} {} {} {s}\n", r.x, r.y, r.w, r.h))
            .collect();
        std::fs::write(path.with_extension("grounds.txt"), grounds).expect("the grounds' file");
        if std::env::var_os("PYREAL_UI_LAYERS").is_some() {
            write_layers(path, h, art);
        }
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rgb: Vec<u8> = (y0..y0 + ph)
        .flat_map(|y| (y * sw + x0..y * sw + x0 + pw).map(|i| (px[i], cover[i])))
        .flat_map(|(p, a)| {
            let c = p.map(|c| {
                let c = if alpha && a > 0.0 { c / a } else { c };
                c.clamp(0.0, 255.0) as u8
            });
            if alpha {
                vec![
                    c[0],
                    c[1],
                    c[2],
                    (a * 255.0).round().clamp(0.0, 255.0) as u8,
                ]
            } else {
                c.to_vec()
            }
        })
        .collect();
    let (sw, sh) = (pw, ph);
    let file = std::fs::File::create(path).expect("the picture's file");
    #[allow(clippy::cast_possible_truncation)]
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), sw as u32, sh as u32);
    enc.set_color(if alpha {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&rgb))
        .expect("the picture written");
}

/// `quads` composited over `px` (and their coverage over `cover`), a screen `size` big.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn paint(
    quads: &[pyreal_horizon::draw::Quad],
    art: &Art,
    (sw, sh): (usize, usize),
    px: &mut [[f32; 3]],
    cover: &mut [f32],
) {
    for q in quads {
        let mut q = pyreal_horizon::draw::on_pixels(q);
        let mut image = q.tex.and_then(|t| art.pixels(t));
        // A large one drawn smaller than its own pixels is made at the size it is drawn, as on the
        // screen.
        let shrunk = q.src.w * q.src.h > 65_536.0 && q.src.w > q.dst.w + 0.01;
        if let Some(own) = image
            .as_ref()
            .filter(|_| shrunk && q.turn == 0.0 && !q.stretched)
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let size = (q.dst.w as u32, q.dst.h as u32);
            if size.0 > 0 && size.1 > 0 {
                let made = pyreal_horizon::resample::resample_pixels(own, q.src, size);
                image = Some(pyreal_horizon::art::Pixels::Colour(Arc::new(made)));
                q.src = pyreal_horizon::draw::Rect::new(0.0, 0.0, q.dst.w, q.dst.h);
            }
        }
        // A turned quad covers its corners' bounds; each pixel is turned back into its own.
        let (sin, cos) = (
            pyreal_primitives::num::math::sinf(q.turn),
            pyreal_primitives::num::math::cosf(q.turn),
        );
        let centre = (q.dst.x + q.dst.w / 2.0, q.dst.y + q.dst.h / 2.0);
        let reach = (q.dst.w.abs() * cos.abs() + q.dst.h.abs() * sin.abs()) / 2.0;
        let tall = (q.dst.w.abs() * sin.abs() + q.dst.h.abs() * cos.abs()) / 2.0;
        let mut r = if q.turn == 0.0 {
            q.dst
        } else {
            pyreal_horizon::draw::Rect::new(
                centre.0 - reach,
                centre.1 - tall,
                2.0 * reach,
                2.0 * tall,
            )
        };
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
        for y in (r.y.max(0.0) as usize)..(r.bottom().min(sh as f32).max(0.0) as usize) {
            for x in (r.x.max(0.0) as usize)..(r.right().min(sw as f32).max(0.0) as usize) {
                let ca = [
                    ((q.colour >> 16) & 0xFF) as f32 / 255.0,
                    ((q.colour >> 8) & 0xFF) as f32 / 255.0,
                    (q.colour & 0xFF) as f32 / 255.0,
                    ((q.colour >> 24) & 0xFF) as f32 / 255.0,
                ];
                let (dx, dy) = (x as f32 + 0.5 - centre.0, y as f32 + 0.5 - centre.1);
                let (fx, fy) = (
                    centre.0 + dx * cos + dy * sin,
                    centre.1 - dx * sin + dy * cos,
                );
                if q.turn != 0.0 && !q.dst.contains(fx, fy) {
                    continue;
                }
                let texel = match &image {
                    // Between its pixels, as the device stretches it.
                    Some(img) if q.stretched => {
                        let u = q.src.x + (fx - q.dst.x) / q.dst.w * q.src.w - 0.5;
                        let v = q.src.y + (fy - q.dst.y) / q.dst.h * q.src.h - 0.5;
                        let mut sum = [0.0f32; 4];
                        for (px, py) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                            let (tx, ty) = (u.floor() + px, v.floor() + py);
                            let part = (1.0 - (u - tx).abs()) * (1.0 - (v - ty).abs());
                            let b = img.pixel(
                                (tx.max(0.0) as u32).min(img.width() - 1),
                                (ty.max(0.0) as u32).min(img.height() - 1),
                            );
                            for (s, k) in sum.iter_mut().zip([2, 1, 0, 3]) {
                                *s += f32::from(b[k]) / 255.0 * part;
                            }
                        }
                        sum
                    }
                    Some(img) => {
                        let u = q.src.x + (fx - q.dst.x) / q.dst.w * q.src.w;
                        let v = q.src.y + (fy - q.dst.y) / q.dst.h * q.src.h;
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
                let c = [texel[0] * ca[0], texel[1] * ca[1], texel[2] * ca[2]];
                let grey = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
                let c = c.map(|c| c + (grey - c) * q.grey);
                let p = &mut px[y * sw + x];
                for k in 0..3 {
                    p[k] = p[k] * (1.0 - a) + 255.0 * c[k] * a;
                }
                let c = &mut cover[y * sw + x];
                *c = *c * (1.0 - a) + a;
            }
        }
    }
}

/// `PYREAL_UI_LAYERS`, with `PYREAL_UI_ALPHA`: the interface cut where each surface's ground begins,
/// each part its own see-through picture (`<name>.layer<n>.png`) and `<name>.layers.txt` listing
/// them with their grounds (`ground x y w h strength surface`), for `engine-view --ui-layers`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn write_layers(path: &Path, h: &Harness, art: &Art) {
    let (sw, sh) = (h.screen.0 as usize, h.screen.1 as usize);
    let list = &h.list;
    // Where each part begins in the quads, and its grounds.
    let mut parts: Vec<(usize, Vec<usize>)> = vec![(0, Vec::new())];
    let mut surface = None;
    for (i, &(at, s)) in list.backdrop_at.iter().enumerate() {
        if surface != Some(s) {
            surface = Some(s);
            parts.push((at, Vec::new()));
        }
        if let Some((_, g)) = parts.last_mut() {
            g.push(i);
        }
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("ui");
    let mut text = String::new();
    for (n, (from, grounds)) in parts.iter().enumerate() {
        let to = parts.get(n + 1).map_or(list.quads.len(), |p| p.0);
        let mut px = vec![[0.0f32; 3]; sw * sh];
        let mut cover = vec![0.0f32; sw * sh];
        paint(
            &list.quads[*from..to.max(*from)],
            art,
            (sw, sh),
            &mut px,
            &mut cover,
        );
        let name = format!("{stem}.layer{n}.png");
        let rgba: Vec<u8> = px
            .iter()
            .zip(&cover)
            .flat_map(|(p, a)| {
                let c = p.map(|c| (if *a > 0.0 { c / a } else { c }).clamp(0.0, 255.0) as u8);
                [
                    c[0],
                    c[1],
                    c[2],
                    (a * 255.0).round().clamp(0.0, 255.0) as u8,
                ]
            })
            .collect();
        let file = std::fs::File::create(path.with_file_name(&name)).expect("a layer's file");
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), sw as u32, sh as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .and_then(|mut w| w.write_image_data(&rgba))
            .expect("a layer's pixels");
        text.push_str(&format!("layer {name}\n"));
        for &g in grounds {
            let (r, strength) = list.backdrops[g];
            let surface = list.backdrop_at[g].1;
            text.push_str(&format!(
                "ground {} {} {} {} {strength} {surface}\n",
                r.x, r.y, r.w, r.h
            ));
        }
    }
    std::fs::write(path.with_extension("layers.txt"), text).expect("the layers' file");
}

/// Not a claim: the screen's top right with the pointer away, on the clock, on the server's name
/// and on the ping, as `<PYREAL_UI_SHOTS>/server-line-<where>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_top_right_line_and_its_tooltips_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        local_time: Some("8:42 PM".into()),
        world: Some("Dereth".into()),
        ping_ms: Some(45.0),
        link_quiet: Some(0.4),
        coords: Some((42.1, 33.7)),
        game_time: Some(("Morningthaw 17, 124 P.Y.".into(), "Foredawn".into())),
        ..GameState::default()
    };
    let k = 2.0;
    let mut h = Harness::with_built_in_art();
    h.screen = (1920.0 * k, 1080.0 * k);
    h.ui.options.scale = Some(k);
    for (name, x) in [
        ("away", 900.0),
        ("clock", 1750.0),
        ("server", 1815.0),
        ("ping", 1870.0),
    ] {
        h.move_to(x * k, 14.0 * k);
        for _ in 0..40 {
            h.frame(&state);
        }
        let part = pyreal_horizon::draw::Rect::new(1480.0 * k, 0.0, 440.0 * k, 130.0 * k);
        let file = dir.join(format!("server-line-{name}.png"));
        write_part(&file, &h, &h.ui.art, Some(part));
    }
}

/// Not a claim: RynthCore's bar where it starts, with a window open, its menu, folded, in rows and
/// upright, in Pyreal's colors and in RynthCore's own, into `<PYREAL_UI_SHOTS>/rynth-bar-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_rynthcore_bar_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::WindowId;
    use pyreal_rynthai_panel::theme::Custom;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let k = 2.0;
    let rynthcore = Custom {
        accent: 0xFF5B_D6C8,
        highlight: 0xFFE8_B23C,
        background: 0xFF10_1820,
        title_bars: 0xFF1A_2733,
        buttons: 0xFF22_303D,
        borders: 0xFF3A_4B5C,
        text: 0xFFD8_E1E8,
        muted: 0xFF84_97A8,
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    for (name, own, rows, vertical, folded, menu) in [
        ("start", false, 1, false, false, false),
        ("own", true, 1, false, false, false),
        ("menu", false, 1, false, false, true),
        ("rows", false, 2, false, false, false),
        ("upright", false, 1, true, false, false),
        ("folded", false, 1, false, true, false),
    ] {
        let mut h = Harness::with_built_in_art();
        h.screen = (1920.0 * k, 1080.0 * k);
        h.ui.options.scale = Some(k);
        h.ui.options.rynth_colours.custom = own;
        h.ui.options.rynth_colours.colours = own.then_some(rynthcore);
        h.ui.windows.change_rynth_bar(|b| {
            b.shown = Some(true);
            b.vertical = vertical;
            b.folded = folded;
            b.set_rows(rows);
        });
        h.ui.windows.open(WindowId::RynthSort, 0.0);
        let at = if menu { (24.0, 24.0) } else { (75.0, 24.0) };
        h.move_to(at.0 * k, at.1 * k);
        for i in 0..40 {
            h.input.down[1] = menu && i == 10;
            h.input.pressed[1] = menu && i == 10;
            h.frame(&state);
        }
        let part = pyreal_horizon::draw::Rect::new(0.0, 0.0, 420.0 * k, 320.0 * k);
        let file = dir.join(format!("rynth-bar-{name}.png"));
        write_part(&file, &h, &h.ui.art, Some(part));
    }
}

/// Not a claim: RynthSuite's Day/Night timer by day and at night, on a clear background, under the
/// pointer and on its box, in Pyreal's colors and in RynthCore's own, and where it starts on the
/// HUD, into `<PYREAL_UI_SHOTS>/day-night-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_day_night_timer_for_a_person_to_look_at() {
    use pyreal_client_contract::view::DayClock;
    use pyreal_rynthai_panel::theme::Custom;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let clock = |day: bool, hour: &str, left: u32| {
        Some(DayClock {
            day,
            hour: hour.into(),
            next_hour: if day { "Evensong" } else { "Dawnsong" }.into(),
            left,
        })
    };
    let k = 2.0;
    let mut h = Harness::with_built_in_art();
    h.screen = (1920.0 * k, 1080.0 * k);
    h.ui.options.scale = Some(k);
    h.ui.windows.show_day_night(true);
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        local_time: Some("8:42 PM".into()),
        world: Some("Dereth".into()),
        ping_ms: Some(45.0),
        link_quiet: Some(0.4),
        coords: Some((42.1, 33.7)),
        ..GameState::default()
    };
    let (away, over) = ((900.0, 500.0), (1500.0, 166.0));
    for (name, own, boxed, at, now) in [
        (
            "day",
            false,
            false,
            away,
            clock(true, "Midsong-and-Half", 1_321),
        ),
        (
            "night",
            false,
            false,
            away,
            clock(false, "Gloaming-and-Half", 250),
        ),
        ("over", false, false, over, clock(false, "Gloaming", 3_810)),
        ("box", false, true, away, clock(true, "Warmtide", 1_010)),
        ("own-day", true, false, away, clock(true, "Midsong", 1_321)),
        ("own-box", true, true, away, clock(false, "Gloaming", 250)),
        ("unknown", false, false, away, None),
    ] {
        let rynthcore = Custom {
            accent: 0xFF5B_D6C8,
            highlight: 0xFFE8_B23C,
            background: 0xFF10_1820,
            title_bars: 0xFF1A_2733,
            buttons: 0xFF22_303D,
            borders: 0xFF3A_4B5C,
            text: 0xFFD8_E1E8,
            muted: 0xFF84_97A8,
        };
        h.ui.options.rynth_colours.custom = own;
        h.ui.options.rynth_colours.colours = own.then_some(rynthcore);
        h.ui.windows.box_day_night(boxed);
        state.day_clock = now;
        h.move_to(at.0 * k, at.1 * k);
        for _ in 0..40 {
            h.frame(&state);
        }
        let part = pyreal_horizon::draw::Rect::new(1020.0 * k, 0.0, 900.0 * k, 400.0 * k);
        let file = dir.join(format!("day-night-{name}.png"));
        write_part(&file, &h, &h.ui.art, Some(part));
    }
}

/// Not a claim: the HUD with the character's vitals part spent, a party of three and the
/// fellowship window open, into `<PYREAL_UI_SHOTS>/<PYREAL_UI_HUD_NAME>.png` (default `hud`).
/// `PYREAL_UI_HUD_LONG` gives the health a ten-digit value, `PYREAL_UI_HUD_BIG` the vitals values
/// in the thousands. `PYREAL_UI_SET` sets preferences first.
/// `PYREAL_UI_HUD_ACTION_ROWS` shows that many shortcut bar rows, their slots filled with the data
/// files' icons when `PYREAL_UI_HUD_DATS` is given.
/// `PYREAL_UI_HUD_SIZE` (`1280x720`), `PYREAL_UI_HUD_SCALE` (`1.5`) and `PYREAL_UI_HUD_ROWS` set the
/// window, the interface scale and the spell bar's rows; `PYREAL_UI_HUD_BARE` leaves the window shut
/// and `PYREAL_UI_HUD_MAGIC` or `PYREAL_UI_HUD_PEACE` puts the character in that stance, and
/// `PYREAL_UI_HUD_MODE` in the combat mode it names by number. `PYREAL_UI_HUD_BOW` wields a
/// shortbow with that many arrows (none at 0).
/// `PYREAL_UI_HUD_FELLOWS` puts that many members (1 to 9) in the fellowship window;
/// `PYREAL_UI_HUD_AI` makes the second and third AI Players with the character leading, and
/// `PYREAL_UI_HUD_OFFER` (`waypoint` or `note`) puts an Advocate's offer up. `PYREAL_UI_HUD_CLICK`
/// (`x,y`) clicks there first. `PYREAL_UI_HUD_ALONE` leaves the character in no fellowship, with
/// two AI Players following them.
/// `PYREAL_UI_HUD_LAYOUT` opens the HUD Layout window; `PYREAL_UI_HUD_KEYS` names the keys, and
/// `PYREAL_UI_HUD_SPELLS` puts that many spells in the first tab; `PYREAL_UI_HUD_STYLE` names
/// the status bar style by its settings word.
/// `PYREAL_UI_HUD_OPEN` opens `character` or `spellbook` in place of the fellowship window.
/// `PYREAL_UI_HUD_WAYPOINT` (`ns,ew`) sets a waypoint, the character standing at
/// `PYREAL_UI_HUD_HERE` (`ns,ew`, default `40.4,34.5`); `PYREAL_UI_HUD_CORPSE` (`ns,ew;ns,ew`) marks
/// corpses there. `PYREAL_UI_HUD_TRACKER` pins a page, a contract and two quest timers to the
/// quest tracker with the rent owed; `journal` or `notebook` also opens that Journal tab.
/// `PYREAL_UI_HUD_EFFECTS` puts beneficial effects in force, four of them in their last minute,
/// and a harmful one; `PYREAL_UI_HUD_DATS` (a data folder) draws their spells' own icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_hud_with_vitals_and_a_fellowship_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{FellowEntry, FellowshipView};
    use pyreal_horizon::ui::game::Vital;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    for item in std::env::var("PYREAL_UI_SET")
        .unwrap_or_default()
        .split(';')
    {
        let Some((name, v)) = item.split_once('=') else {
            continue;
        };
        let v = v.trim();
        let value = match v {
            "true" => PrefValue::Bool(true),
            "false" => PrefValue::Bool(false),
            _ => v.parse::<i32>().map_or_else(
                |_| PrefValue::Float(v.parse::<f32>().expect("a preference's value")),
                PrefValue::Int,
            ),
        };
        let _ = store::set_value(name.trim(), value);
    }
    let long = std::env::var_os("PYREAL_UI_HUD_LONG").is_some();
    let big = std::env::var_os("PYREAL_UI_HUD_BIG").is_some();
    let vital = |current, max| Vital { current, max };
    let member =
        |id: u32, name: &str, level, hp: (u32, u32), sp: (u32, u32), mp: (u32, u32)| FellowEntry {
            id: pyreal_primitives::ObjectId(id),
            name: name.into(),
            level,
            xp_percent: 33,
            xp_permille: 330,
            current_health: hp.0,
            max_health: hp.1,
            current_stamina: sp.0,
            max_stamina: sp.1,
            current_mana: mp.0,
            max_mana: mp.1,
        };
    let env = |name: &str| std::env::var(name).ok();
    // The keys as the key map names them, for the slots' corners: the shortcuts' with and
    // without Ctrl, the spell bar's first row's, and the later rows' as the layout gives them.
    let key_bindings = env("PYREAL_UI_HUD_KEYS").map(|_| {
        use pyreal_client_contract::actions::pyreal::USE_SPELL_SLOT_13;
        let numbers = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="];
        let row = |action: u32, keys: Vec<String>| pyreal_horizon::ui::game::KeyRow {
            map: 0,
            action,
            group: 0,
            caption: String::new(),
            keys,
            changed: false,
        };
        let mut rows = Vec::new();
        for (i, n) in (0u32..).zip(numbers) {
            rows.push(row(0x1000_0042 + i, vec![n.into(), format!("CMD+{n}")]));
            rows.push(row(0x1000_0065 + i, vec![n.into()]));
            for (r, held) in (0u32..).zip(["ALT+", "SHIFT+", "CMD+ALT+", "ALT+SHIFT+"]) {
                rows.push(row(
                    USE_SPELL_SLOT_13.0 + r * 12 + i,
                    vec![format!("{held}{n}")],
                ));
            }
        }
        pyreal_horizon::ui::game::KeyBindingsView {
            rows,
            ..Default::default()
        }
    });
    // The fellowship window's members, 1 to 9.
    let fellows: usize = env("PYREAL_UI_HUD_FELLOWS")
        .and_then(|n| n.parse().ok())
        .unwrap_or(3)
        .clamp(1, 9);
    // A first spell tab of this many spells, for the spell bar's rows and its scroll.
    let spells: usize = env("PYREAL_UI_HUD_SPELLS")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let ai = env("PYREAL_UI_HUD_AI").is_some();
    let offer = env("PYREAL_UI_HUD_OFFER").map(|kind| {
        let (title, text) = if kind == "note" {
            (
                "Journal Note Offered",
                "~Advocate Tamsin offers you a note for your journal called Drudges.",
            )
        } else {
            (
                "Waypoint Offered",
                "~Advocate Tamsin offers you a waypoint to Holtburg square at 42.1N 33.6E.",
            )
        };
        pyreal_horizon::ui::game::Prompt {
            id: 1,
            text: text.into(),
            question: true,
            modal: false,
            waiting: 0,
            offer: Some(title.into()),
        }
    });
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        key_bindings,
        spell_tabs: vec![(1..=u32::try_from(spells).unwrap_or(0)).collect()],
        level: 60,
        total_xp: 1_234_567,
        xp_this: Some(40_000),
        xp_next: Some(100_000),
        combat_mode: if env("PYREAL_UI_HUD_MAGIC").is_some() {
            pyreal_client_contract::combat_mode::MAGIC
        } else if env("PYREAL_UI_HUD_PEACE").is_some() {
            pyreal_client_contract::combat_mode::NONCOMBAT
        } else {
            env("PYREAL_UI_HUD_MODE")
                .and_then(|m| m.parse().ok())
                .unwrap_or(pyreal_client_contract::combat_mode::UNDEF)
        },
        health: if long {
            vital(1_234_567_890, 2_000_000_000)
        } else if big {
            vital(123_456, 150_000)
        } else {
            vital(287, 350)
        },
        stamina: if big {
            vital(4_321, 5_000)
        } else {
            vital(410, 410)
        },
        mana: if big {
            vital(999, 1_200)
        } else {
            vital(125, 300)
        },
        fellowship: vec![
            (
                "Aldren".into(),
                vital(180, 240),
                vital(300, 300),
                vital(90, 200),
                false,
            ),
            (
                "Mirelle".into(),
                vital(60, 200),
                vital(150, 260),
                vital(240, 320),
                false,
            ),
        ],
        fellowship_view: Some(FellowshipView {
            name: "The Wanderers".into(),
            leader: pyreal_primitives::ObjectId(1),
            members: [
                member(1, "Tester", 60, (287, 350), (410, 410), (125, 300)),
                member(2, "Aldren", 58, (180, 240), (300, 300), (90, 200)),
                member(3, "Mirelle", 61, (60, 200), (150, 260), (240, 320)),
                member(4, "Corvin", 57, (200, 230), (280, 300), (60, 180)),
                member(5, "Isolde", 63, (250, 260), (320, 320), (300, 330)),
                member(6, "Brannoc", 55, (100, 220), (200, 280), (50, 150)),
                member(7, "Seraphine", 62, (210, 250), (260, 300), (280, 310)),
                member(8, "Torvald", 59, (230, 245), (290, 310), (70, 160)),
                member(9, "Wynna", 60, (190, 235), (240, 290), (220, 300)),
            ]
            .into_iter()
            .take(fellows)
            .collect(),
            ..FellowshipView::default()
        }),
        prompts: offer.into_iter().collect(),
        ..GameState::default()
    };
    let pair = |v: String| {
        let (a, b) = v.split_once(',')?;
        Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
    };
    if let Some(arrows) = env("PYREAL_UI_HUD_BOW").and_then(|n| n.parse::<u32>().ok()) {
        use pyreal_horizon::ui::game::Item;
        use pyreal_rules::slots::loc;
        let wielded = |n: u32, name: &str, worn: u32, stack: u32| Item {
            id: pyreal_primitives::ObjectId(0x8000_0600 + n),
            name: name.into(),
            stack: Some(stack),
            worn,
            equip_locations: worn,
            useability: 0,
            ammo_type: 0x1,
            ..Item::default()
        };
        state
            .equipped
            .push(wielded(0, "Shortbow", loc::MISSILE_WEAPON, 1));
        if arrows > 0 {
            state
                .equipped
                .push(wielded(1, "Arrow", loc::MISSILE_AMMO, arrows));
        }
    }
    let waypoint = env("PYREAL_UI_HUD_WAYPOINT").and_then(pair);
    let corpses = env("PYREAL_UI_HUD_CORPSE").unwrap_or_default();
    if waypoint.is_some() || !corpses.is_empty() {
        let here = env("PYREAL_UI_HUD_HERE")
            .and_then(pair)
            .unwrap_or((40.4, 34.5));
        state.here = Some(here);
        #[allow(clippy::cast_possible_truncation)]
        let coords = (here.0 as f32, here.1 as f32);
        state.coords = Some(coords);
    }
    if env("PYREAL_UI_HUD_ALONE").is_some() {
        state.player_id = Some(pyreal_primitives::ObjectId(1));
        state.fellowship_view = None;
        state.fellowship.clear();
        state.ai_fellows = [(2, "~Tamsin", "defensive"), (3, "~Corvin", "aggressive")]
            .into_iter()
            .map(
                |(id, name, mode)| pyreal_client_contract::view::AiFellowView {
                    id: pyreal_primitives::ObjectId(id),
                    name: name.into(),
                    mode: mode.into(),
                    in_fellowship: false,
                },
            )
            .collect();
    }
    if ai {
        state.player_id = Some(pyreal_primitives::ObjectId(1));
        if let Some(f) = state.fellowship_view.as_mut() {
            for m in f.members.iter_mut().skip(1).take(2) {
                m.name = format!("~{}", m.name);
            }
        }
        for (name, ..) in state.fellowship.iter_mut().take(2) {
            *name = format!("~{name}");
        }
        state.ai_fellows = [(2, "~Aldren", "heal"), (3, "~Mirelle", "assist")]
            .into_iter()
            .take(fellows.saturating_sub(1))
            .map(
                |(id, name, mode)| pyreal_client_contract::view::AiFellowView {
                    id: pyreal_primitives::ObjectId(id),
                    name: name.into(),
                    mode: mode.into(),
                    in_fellowship: true,
                },
            )
            .collect();
    }
    // The spellbook's spells, every school and level shown.
    let schools = [
        "",
        "Flame Bolt",
        "Heal Self",
        "Blood Drinker",
        "Strength Self",
    ];
    let levels = ["I", "II", "III", "IV", "V", "VI", "VII"];
    state.spells = (1u32..=4)
        .flat_map(|school| (1u32..=7).map(move |level| (school, level)))
        .map(|(school, level)| pyreal_horizon::ui::game::Spell {
            id: school * 100 + level,
            name: format!(
                "{} {}",
                schools[school as usize],
                levels[level as usize - 1]
            ),
            school,
            level,
            charge: None,
            ac_icon: 0,
            icon_power: 0,
            bitfield: 0,
            topic: None,
        })
        .collect();
    if env("PYREAL_UI_HUD_EFFECTS").is_some() {
        state.effects = [
            ("Strength Self VI", false, 52.0),
            ("Armor Self VI", false, 37.0),
            ("Focus Self VI", false, 21.0),
            ("Regeneration Self VI", false, 7.0),
            ("Quickness Self VI", false, 1650.0),
            ("Imperil Other V", true, 140.0),
        ]
        .into_iter()
        .map(|(name, harmful, left)| pyreal_horizon::ui::game::Effect {
            spell: 0,
            layered: 0,
            name: name.into(),
            ac_icon: 0,
            harmful,
            remaining: Some(left),
            superseded: false,
        })
        .collect();
    }
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let action_rows = env("PYREAL_UI_HUD_ACTION_ROWS").and_then(|s| s.parse().ok());
    // The spells' own icons, by name, from the data files' spell table.
    if let Some(dats) = env("PYREAL_UI_HUD_DATS") {
        use pyreal_assets::Decode as _;
        use pyreal_horizon::art::AcArt as _;
        use pyreal_primitives::AssetSource as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        let id = pyreal_primitives::DataId(0x0E00_000E);
        let table = pyreal_assets::tables::SpellTable::decode_payload(
            id,
            &store.read(id).expect("the spell table"),
        )
        .expect("the spell table decodes");
        for e in &mut state.effects {
            if let Some((spell, b)) = table.spells.iter().find(|(_, b)| b.name == e.name) {
                e.spell = *spell;
                e.ac_icon = b.icon;
            }
        }
        if action_rows.is_some() {
            state.shortcuts = component_shortcuts(&store, 31);
        }
        art.set_ac_store(Arc::new(store));
    }
    let size = env("PYREAL_UI_HUD_SIZE")
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
        })
        .unwrap_or((W as f32, H as f32));
    let options = pyreal_horizon::options::HorizonOptions {
        scale: env("PYREAL_UI_HUD_SCALE").and_then(|s| s.parse().ok()),
        status_style: env("PYREAL_UI_HUD_STYLE")
            .and_then(|w| pyreal_horizon::ui::hud::StatusStyle::from_word(&w))
            .unwrap_or_default(),
        spell_rows: env("PYREAL_UI_HUD_ROWS")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1),
        action_rows: action_rows.unwrap_or(1),
        ..Default::default()
    };
    let tracker = env("PYREAL_UI_HUD_TRACKER");
    if tracker.is_some() {
        tracker_state(&mut state);
    }
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: size,
    };
    h.frame(&state);
    if let Some(kind) = &tracker {
        use pyreal_horizon::ui::panels::tracker::Pin;
        let page = Pin::page(&state.journal.pages[0]).expect("a named page");
        for pin in [
            page,
            Pin::Contract(7),
            Pin::Quest("colosseum".into()),
            Pin::Heard("Quest from Ayn Tayan".into()),
        ] {
            h.ui.windows.tracker.pin(pin, &state);
        }
        if kind == "journal" || kind == "notebook" {
            use pyreal_horizon::ui::panels::JournalTab;
            h.ui.windows.open(WindowId::Journal, 0.0);
            h.ui.windows.show_journal_tab(if kind == "notebook" {
                JournalTab::Notebook
            } else {
                JournalTab::Timers
            });
        }
    }
    if let Some((ns, ew)) = waypoint {
        h.ui.windows
            .waypoints
            .set(pyreal_horizon::ui::waypoint::Waypoint { ns, ew, name: None });
    }
    for (ns, ew) in corpses
        .split_terminator(';')
        .filter_map(|c| pair(c.to_owned()))
    {
        let at = pyreal_horizon::ui::corpse::Corpse {
            ns,
            ew,
            in_dungeon: false,
            cell: None,
            z: None,
        };
        h.ui.windows.waypoints.corpse.mark(at, 0.0);
    }
    if env("PYREAL_UI_HUD_LAYOUT").is_some() {
        h.ui.windows.open(WindowId::Layout, 0.0);
    } else if let Some(open) = env("PYREAL_UI_HUD_OPEN") {
        h.ui.windows.open(
            if open == "spellbook" {
                WindowId::Actions
            } else {
                WindowId::Character
            },
            0.0,
        );
    } else if env("PYREAL_UI_HUD_BARE").is_none() {
        h.ui.windows.open(WindowId::Social, 0.0);
    }
    settle(&mut h, &state);
    if let Some((x, y)) = env("PYREAL_UI_HUD_CLICK").and_then(|c| {
        let (x, y) = c.split_once(',')?;
        Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
    }) {
        h.move_to(x, y);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        settle(&mut h, &state);
    }
    let name = std::env::var("PYREAL_UI_HUD_NAME").unwrap_or_else(|_| "hud".into());
    write(&dir.join(format!("{name}.png")), &h, &art);
}

/// A character with vitals and skills, for a window with something in it.
fn skilled() -> GameState {
    use pyreal_horizon::ui::game::{Skill, Vital};
    let vital = |current, max| Vital { current, max };
    let names = [
        "Arcane Lore",
        "Assess Creature",
        "Creature Enchantment",
        "Healing",
        "Item Enchantment",
        "Jump",
        "Life Magic",
        "Loyalty",
        "Magic Defense",
        "Mana Conversion",
        "Melee Defense",
        "Run",
        "War Magic",
    ];
    GameState {
        in_world: true,
        name: "Tester".into(),
        level: 60,
        total_xp: 1_234_567,
        unassigned_xp: 250_000,
        xp_this: Some(40_000),
        xp_next: Some(100_000),
        health: vital(287, 350),
        stamina: vital(410, 410),
        mana: vital(125, 300),
        skills: (6u32..)
            .zip(names)
            .map(|(id, name)| Skill {
                name: name.into(),
                value: 150 + id * 7,
                training: 2,
                id,
                cost: 100 * id,
                cost_10: 1000 * id,
                ..Default::default()
            })
            .collect(),
        ..GameState::default()
    }
}

/// The menus of the menu bar's Character and System buttons and of the RynthCore bar, each open
/// with the Character window over its place, to `menu-*.png` in `PYREAL_UI_SHOTS`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_hud_s_menus_over_a_window_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::rynth_bar::ELEMENT;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = skilled();
    for (name, along) in [("character", 23.0), ("system", 239.0), ("rynth-bar", 0.0)] {
        let mut h = Harness::with_built_in_art();
        h.ui.windows.show_rynth_bar(name == "rynth-bar");
        settle(&mut h, &state);
        let (at, button) = if name == "rynth-bar" {
            let grip = h.ui.windows.rynth_bar.grip.expect("the grip");
            (h.ui.hud.layout.map_rect(ELEMENT, grip, 1.0), 1)
        } else {
            let mut all = h.ui.hud.layout.outlines.iter();
            let bar = all.find(|(n, _)| n == "menu").expect("the menu bar").1;
            let at = pyreal_horizon::draw::Rect::new(bar.x + along, bar.y, 0.0, bar.h);
            (at, 0)
        };
        h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
        h.frame(&state);
        h.input.pressed[button] = true;
        h.frame(&state);
        settle(&mut h, &state);
        let menu = h.input.popups_last.last().expect("the open menu").rect;
        h.ui.windows.open(WindowId::Character, 0.0);
        settle(&mut h, &state);
        let window = h.ui.windows.rects(1.0).last().expect("the window").1;
        // Clear of the bar the menu hangs from.
        let y = if button == 0 {
            menu.bottom() - window.h
        } else {
            menu.y
        };
        let mut st = h.ui.windows.state(WindowId::Character);
        st.pos = Some((menu.x - 260.0, y));
        h.ui.windows.set_state(WindowId::Character, st);
        h.move_to(menu.x + 60.0, menu.y + 50.0);
        settle(&mut h, &state);
        let art = Arc::clone(&h.ui.art);
        write(&dir.join(format!("menu-{name}.png")), &h, &art);
    }
}

/// The Character window over the shortcut bar as it is, the same with the bar kept always on top,
/// and HUD Layout with a mark on each element, to `on-top-*.png` in `PYREAL_UI_SHOTS`.
/// `PYREAL_UI_HUD_DATS` (a data folder) fills the bar with components' icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_window_over_a_bar_and_the_bar_kept_on_top_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let mut state = skilled();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Ok(dats) = std::env::var("PYREAL_UI_HUD_DATS") {
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        state.shortcuts = component_shortcuts(&store, 12);
        art.set_ac_store(Arc::new(store));
    }
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    let bar =
        h.ui.hud
            .drop_slots
            .iter()
            .map(|(r, _)| *r)
            .reduce(|a, b| {
                let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                let (x1, y1) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
                pyreal_horizon::draw::Rect::new(x, y, x1 - x, y1 - y)
            })
            .expect("the shortcut bar");
    h.ui.windows.open(WindowId::Character, 0.0);
    settle(&mut h, &state);
    let rects = h.ui.windows.rects(1.0);
    let window = rects.last().expect("the window").1;
    let mut st = h.ui.windows.state(WindowId::Character);
    st.pos = Some((bar.x + bar.w * 0.4, bar.y + 70.0 - window.h));
    h.ui.windows.set_state(WindowId::Character, st);
    h.move_to(-100.0, -100.0);
    settle(&mut h, &state);
    write(&dir.join("on-top-off.png"), &h, &art);
    h.ui.hud.layout.set_on_top("hotbars", true);
    settle(&mut h, &state);
    write(&dir.join("on-top-on.png"), &h, &art);
    h.ui.windows.close(WindowId::Character);
    h.ui.windows.open(WindowId::Layout, 0.0);
    settle(&mut h, &state);
    let mut marks = h.ui.hud.layout.marks.iter();
    let mark = marks.find(|(n, _)| n == "hotbars").expect("its mark").1;
    h.move_to(mark.x + mark.w / 2.0, mark.y + mark.h / 2.0);
    settle(&mut h, &state);
    write(&dir.join("on-top-marks.png"), &h, &art);
}

/// The first `count` slots of the shortcut bar filled with spell components, for their icons.
fn component_shortcuts(
    store: &pyreal_dat::RetailDatStore,
    count: usize,
) -> Vec<pyreal_horizon::ui::game::Shortcut> {
    use pyreal_assets::Decode as _;
    use pyreal_primitives::AssetSource as _;
    let id = pyreal_primitives::DataId(0x0E00_000F);
    let bytes = store.read(id).expect("the component table");
    let table = pyreal_assets::tables::SpellComponentTable::decode_payload(id, &bytes)
        .expect("the component table decodes");
    let shown = table.components.values().filter(|c| c.icon != 0);
    shown
        .step_by(3)
        .take(count)
        .zip(0u32..)
        .map(|(c, i)| pyreal_horizon::ui::game::Shortcut {
            index: i,
            name: c.name.clone(),
            object: Some(pyreal_primitives::ObjectId(0x5000_0000 + i)),
            spell: None,
            ac_icon: Some(c.icon),
            cooldown: None,
            look: None,
        })
        .collect()
}

/// The quest tracker's things for the HUD picture: a page with a timer, a contract, a quest timer
/// from the world and one heard in chat, and the rent owed in two days.
fn tracker_state(state: &mut GameState) {
    use pyreal_client_contract::journal::{HeardTimer, JournalPage, QuestTimerView};
    use pyreal_client_contract::view::{ContractEntry, HouseDataView};
    state.clock = 1_000.0;
    state.wall = 1_800_000_000;
    let page = JournalPage {
        title: "Drudge Hideout key".into(),
        page_number: 1,
        made: 1_700_000_000,
        timer_running: true,
        timer_stamp: 1_000.0 + 2.0 * 3_600.0 + 840.0,
        ..JournalPage::default()
    };
    state.journal.pages = vec![page.clone()];
    state.journal.draft = page;
    state.journal.current_page = 1;
    state.journal.loaded = true;
    state.journal.quests_known = true;
    state.journal.quests = vec![QuestTimerView {
        name: "colosseum".into(),
        title: "Colosseum".into(),
        min_delta: 72_000,
        ready_at: Some(f64::NEG_INFINITY),
        ..QuestTimerView::default()
    }];
    state.journal.heard = vec![HeardTimer {
        title: "Quest from Ayn Tayan".into(),
        ready_at: 1_000.0 + 15.0 * 3_600.0 + 1_800.0,
        seconds: 57_600,
    }];
    state.contracts = vec![ContractEntry {
        contract_id: 7,
        name: "Hunting Olthoi in the Deep".into(),
        status: "12 of 30 slain".into(),
        ..ContractEntry::default()
    }];
    state.world_services.house = Some(HouseDataView {
        rent_owed: true,
        maintenance_next_due: 1_800_000_000 + 2 * 86_400 + 3 * 3_600,
        ..HouseDataView::default()
    });
}

/// Not a claim: an instrument that draws character creation's Profession, Attributes, Skills and
/// Name pages over the world's own tables, with the interface's own art, into
/// `<PYREAL_UI_SHOTS>/creation-<era>-<heritage>-<preset>-<page>.png`.
///
/// - `PYREAL_UI_ERA`: `launch`, `infiltration` or `eor` (default all three).
/// - `PYREAL_UI_PROFILE`: a world profile whose rules the world has, over the End of Retail files
///   with February 2005's old skills (`dark-destiny`).
/// - `PYREAL_UI_CREATION`: `heritage:preset` pairs, `;` between (default a few per era). A preset
///   the heritage cannot take is shown dimmed and explained.
/// - `PYREAL_UI_CHANGE`: when set, lowers Self by ten after choosing, to show a changed preset.
/// - `PYREAL_UI_SCALE`: the interface scale (default the window's own).
/// - `PYREAL_UI_ALL_PAGES`: when set, draws every page, not only those four.
/// - `PYREAL_UI_WHEEL`: `x,y,ticks`, the wheel turned there on each page (negative scrolls down).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder and have the dats"]
fn draw_the_creation_pages_for_a_person_to_look_at() {
    use pyreal_horizon::ui::creation::{Creation, Step};
    use pyreal_primitives::EraId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let eras: Vec<EraId> = std::env::var("PYREAL_UI_ERA").map_or_else(
        |_| EraId::ALL.to_vec(),
        |s| s.split(',').filter_map(EraId::parse).collect(),
    );
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let profile = env("PYREAL_UI_PROFILE");
    let rules = profile.as_deref().map_or_else(Default::default, |p| {
        pyreal_rules::world::profile_rules(p).expect("a world profile")
    });
    for era in eras {
        let store = if era == EraId::Eor || profile.is_some() {
            pyreal_dat::testing::open_store_or_fail()
        } else {
            pyreal_dat::testing::open_classic_store_or_fail()
        };
        let mut tables = pyreal_chargen::CreationTables::read(&store).expect("the tables");
        if profile.is_some() {
            let old = pyreal_dat::testing::open_classic_store_or_fail();
            let old = pyreal_chargen::CreationTables::read(&old).expect("the 2005 tables");
            for (id, skill) in old.skills.skills {
                tables.skills.skills.entry(id).or_insert(skill);
            }
        }
        let tables = std::rc::Rc::new(tables);
        let texts = std::rc::Rc::new(pyreal_chargen::CreationTexts::read(&store, &tables.chargen));
        let default = match era {
            EraId::Launch => "1:four;1:fourmana;3:fighter",
            EraId::Infiltration => "1:og;1:hfight;3:hfight;2:archer",
            EraId::Eor => "1:og;9:martyr;5:sarch",
        };
        let picks = std::env::var("PYREAL_UI_CREATION").unwrap_or_else(|_| default.into());
        let state = GameState {
            era: Some(era.features()),
            era_id: era,
            creation_skills: rules.skills_offered(era),
            free_slot: Some(0),
            full_screen: Some(false),
            ..GameState::default()
        };
        for pick in picks.split(';') {
            let Some((heritage, preset)) = pick.split_once(':') else {
                continue;
            };
            let heritage: u32 = heritage.trim().parse().expect("a heritage key");
            let options = pyreal_horizon::options::HorizonOptions {
                scale: env("PYREAL_UI_SCALE").and_then(|s| s.parse().ok()),
                ..Default::default()
            };
            let mut h = Harness {
                ui: HorizonUi::new(Arc::clone(&art), options),
                list: DrawList::default(),
                input: InputFrame::default(),
                screen: (W as f32, H as f32),
            };
            let mut c = Creation::new(Rc::clone(&tables), Rc::clone(&texts), true, 0);
            assert!(c.state.choose_heritage(&tables, heritage), "{pick}");
            c.step = Step::Profession;
            h.ui.screen = pyreal_horizon::ui::Screen::Creation;
            h.ui.pregame.creation = Some(c);
            h.frame(&state);
            if let Some(c) = h.ui.pregame.creation.as_mut() {
                assert!(c.show_preset(preset.trim()), "{pick}");
                if std::env::var_os("PYREAL_UI_CHANGE").is_some() {
                    let s = c.state.get(pyreal_chargen::Attr::Self_);
                    c.state.set_attribute(pyreal_chargen::Attr::Self_, s - 10);
                }
            }
            let steps = if env("PYREAL_UI_ALL_PAGES").is_some() {
                vec![
                    Step::Heritage,
                    Step::Sex,
                    Step::Profession,
                    Step::Attributes,
                    Step::Skills,
                    Step::Town,
                    Step::Name,
                ]
            } else {
                vec![Step::Profession, Step::Attributes, Step::Skills, Step::Name]
            };
            for step in steps {
                if let Some(c) = h.ui.pregame.creation.as_mut() {
                    c.step = step;
                    if step == Step::Name {
                        c.random_name();
                    }
                }
                settle(&mut h, &state);
                if let Some((x, y, n)) = env("PYREAL_UI_WHEEL").and_then(|w| {
                    let v: Vec<f32> = w.split(',').filter_map(|n| n.trim().parse().ok()).collect();
                    (v.len() == 3).then(|| (v[0], v[1], v[2]))
                }) {
                    h.move_to(x, y);
                    h.input.wheel = n;
                    settle(&mut h, &state);
                }
                let name = format!(
                    "creation-{}-{heritage}-{}-{step:?}.png",
                    era.name(),
                    preset.trim()
                )
                .to_lowercase();
                write(&dir.join(name), &h, &art);
            }
        }
    }
}

/// Not a claim: draws the tooltips of skills in the Character window and on character creation's
/// Skills page into `<PYREAL_UI_SHOTS>/skill-*.png`, their texts from the data files.
///
/// - `PYREAL_UI_SKILLS`: the skills by name, `;` between, `+` before one for Show Skill Formulas.
/// - `PYREAL_UI_SCALE`: the interface scale, on the smallest window it is offered on.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder and have the dats"]
fn draw_the_skill_tooltips_for_a_person_to_look_at() {
    use pyreal_horizon::ui::creation::{Creation, Step};
    use pyreal_horizon::ui::game::{Modifiers, Skill};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = Arc::new(pyreal_dat::testing::open_store_or_fail());
    let tables = pyreal_chargen::CreationTables::read(&store).expect("the tables");
    let wanted = std::env::var("PYREAL_UI_SKILLS")
        .unwrap_or_else(|_| "Shield;Dirty Fighting;+Recklessness;+Deception".into());
    let scale: Option<f32> = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|s| s.parse().ok());
    let screen = scale.map_or((W as f32, H as f32), |s| {
        let (w, h) = pyreal_horizon::scale::smallest_window(s);
        (w as f32, h as f32)
    });
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    pyreal_horizon::art::AcArt::set_ac_store(&*art, Arc::clone(&store));
    let harness = |formulas: bool| Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                scale,
                skill_formulas: formulas,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen,
    };
    let name_of = |step: &str, name: &str| {
        let at = scale.map_or(String::new(), |s| format!("-at-{s}"));
        format!("skill-{step}-{}{at}.png", name.replace(' ', "-")).to_lowercase()
    };
    for (i, asked) in wanted.split(';').enumerate() {
        let name = asked.trim_start_matches('+');
        let (id, base) = tables
            .skills
            .skills
            .iter()
            .find(|(_, s)| s.name == name)
            .unwrap_or_else(|| panic!("no skill {name}"));
        let f = &base.formula;
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            skill_credits: 10,
            skills: vec![Skill {
                name: base.name.clone(),
                description: base.description.clone(),
                value: 235,
                modifiers: Modifiers::of(200, 235, 0),
                // Specialized, trained, then untrained, usable or not as the table has it.
                training: 3 - u32::try_from(i % 3).unwrap_or(0),
                unusable: i % 3 == 2 && base.min_level > 1,
                id: *id,
                icon: Some(base.icon),
                cost: base.trained_cost.unsigned_abs(),
                formula: pyreal_presentation::stats::skill_formula(
                    &pyreal_client_contract::view::SkillBaseFormula {
                        attr1: f.attr1,
                        attr2: f.attr2,
                        mult1: f.x,
                        mult2: f.y,
                        add: f.w,
                        divisor: f.z,
                    },
                ),
                from_attributes: 67,
                ..Skill::default()
            }],
            ..GameState::default()
        };
        let mut h = harness(asked.starts_with('+'));
        h.ui.windows.open(WindowId::Character, 0.0);
        settle(&mut h, &state);
        panes::character::to_skills(&mut h, &state);
        let row = panes::character::rows(&h)[0];
        h.move_to(row.x + 60.0, row.y + row.h / 2.0);
        settle(&mut h, &state);
        write(&dir.join(name_of("window", name)), &h, &art);
        if state.skills[0].training == 1 {
            h.move_to(row.right() + 20.0, row.y + row.h / 2.0);
            settle(&mut h, &state);
            write(&dir.join(name_of("train", name)), &h, &art);
        }
    }
    // Character creation, over the first skill.
    let texts = pyreal_chargen::CreationTexts::read(&store, &tables.chargen);
    let mut c = Creation::new(Rc::new(tables), Rc::new(texts), true, 0);
    c.step = Step::Skills;
    let mut h = harness(false);
    h.ui.screen = pyreal_horizon::ui::Screen::Creation;
    h.ui.pregame.creation = Some(c);
    let state = GameState {
        free_slot: Some(0),
        full_screen: Some(false),
        ..GameState::default()
    };
    settle(&mut h, &state);
    let k = h.ui.layout_scale(h.screen);
    let targets = &h.input.nav.last.targets;
    let row = targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| r.w > 250.0 * k && r.h < 30.0 * k)
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .expect("a skill's row");
    h.move_to(row.x + 60.0 * k, row.y + row.h / 2.0);
    settle(&mut h, &state);
    write(&dir.join(name_of("creation", "first")), &h, &art);
}

/// Not a claim: draws the Admin window's every page, then Spawn or Travel searching, into
/// `PYREAL_UI_SHOTS`. `PYREAL_ADMIN_WEENIES` names a weenie list to search (a world's `/weenies`
/// saved to a file), `PYREAL_ADMIN_DATS` a folder of retail data files for the icons, and
/// `PYREAL_ADMIN_FIND` the searches, `;` between.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_every_admin_section_for_a_person_to_look_at() {
    use pyreal_client_runtime::weenie_list::WeenieListState;
    use pyreal_horizon::art::AcArt as _;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let weenies = std::env::var_os("PYREAL_ADMIN_WEENIES").map(|p| {
        let text = std::fs::read_to_string(p).expect("the weenie list");
        Arc::new(
            pyreal_client_model::cmd::weenies::WeenieList::parse(&text).expect("a weenie list"),
        )
    });
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        is_admin: true,
        weenies: weenies.map(WeenieListState::Ready),
        ..GameState::default()
    };
    state.target = Some(pyreal_horizon::ui::game::Target {
        id: pyreal_primitives::ObjectId(0x8000_1A2C),
        name: "Drudge Skulker".into(),
        level: Some(8),
        ..Default::default()
    });
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_ADMIN_DATS") {
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files");
        art.set_ac_store(Arc::new(store));
    }
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::Admin, 0.0);
    for section in 0..pyreal_horizon::ui::panels::admin::PAGES.len() {
        h.ui.windows.admin.tab = section;
        settle(&mut h, &state);
        write(&dir.join(format!("admin-section{section}.png")), &h, &art);
    }
    h.ui.windows.admin.tab = 0;
    let finds = std::env::var("PYREAL_ADMIN_FIND").unwrap_or_default();
    for (n, find) in finds.split(';').filter(|f| !f.is_empty()).enumerate() {
        let (find, only) = find.split_once('|').unwrap_or((find, "All"));
        use pyreal_horizon::ui::panels::admin::{field, page};
        if only == "Places" {
            h.ui.windows.admin.tab = page::TRAVEL;
            h.ui.windows.admin.set_field(field::PLACE, find);
        } else {
            h.ui.windows.admin.tab = page::SPAWN;
            h.ui.windows.admin.set_field(field::FIND, find);
            let only = pyreal_client_model::cmd::weenies::Only::ALL
                .into_iter()
                .find(|o| o.name() == only)
                .unwrap_or_default();
            h.ui.windows.admin.set_only(only);
        }
        settle(&mut h, &state);
        write(&dir.join(format!("admin-find{n}.png")), &h, &art);
    }
}

/// Not a claim: the map window over a world's own data files and the places of its era, into
/// `<PYREAL_UI_SHOTS>/<PYREAL_MAP_NAME>.png` (default `map`).
/// `PYREAL_MAP_DATS` names the data files' folder (the end of retail's, or a `portal.dat` and
/// `cell.dat` pair); `PYREAL_MAP_ERA` the era (`launch`, `infiltration`, `eor`);
/// `PYREAL_MAP_ADMIN` draws an administrator's map; `PYREAL_MAP_AT` (`42.2,33.8`) and
/// `PYREAL_MAP_ZOOM` (`4`) the view; `PYREAL_MAP_POINT` (`42.2,33.8`) where the pointer rests;
/// `PYREAL_MAP_PLACES` a places document to draw in place of the built-in ones.
/// `PYREAL_MAP_LINK` (`42.2,33.8`) opens the map as a coordinate link does, at that place.
/// `PYREAL_MAP_CORPSE` (`42.2,33.8;41,34`) marks corpses, and `PYREAL_MAP_WAYPOINT` sets a waypoint.
/// `PYREAL_MAP_SPAWNS` draws made-up spawn regions about the view's middle, three of them picked.
/// `PYREAL_MAP_WALK` (`42.1,33.6;41.4,33.3`) walks a player through those places first, a step
/// every 50 metres between them, so the places come across join the map.
/// `PYREAL_MAP_COORDS` (`42.1,33.6`) gives the player's coordinates.
/// `PYREAL_MAP_PAGE` (`42.2,33.8;Drudge camp`) puts a journal page with that place and name on
/// the map. `PYREAL_MAP_MENU` (`42.2,33.8`) opens the right-click menu at that place, and
/// `PYREAL_MAP_RYNTHSUITE` turns RynthSuite on. `PYREAL_MAP_SIZE` (`1000,1000`) sizes the window, in layout units, and
/// `PYREAL_MAP_PICTURE` cuts the shot to the map in it.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_map_and_its_places_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::map::{map_pixel, OVERVIEW_KEY};
    use pyreal_primitives::EraId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let dats = std::path::PathBuf::from(dats);
    let store = if dats.join("portal.dat").exists() {
        pyreal_dat::RetailDatStore::open_classic_dir(&dats)
    } else {
        pyreal_dat::RetailDatStore::open_dir(&dats)
    }
    .expect("the data files open");
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)));
    art.set_ac_store(Arc::new(store));
    let pair = |v: String| {
        let (a, b) = v.split_once(',').expect("ns,ew");
        (
            a.trim().parse::<f64>().expect("ns"),
            b.trim().parse::<f64>().expect("ew"),
        )
    };
    #[allow(clippy::cast_possible_truncation)]
    let coords = env("PYREAL_MAP_COORDS")
        .map(pair)
        .map(|(ns, ew)| (ns as f32, ew as f32));
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        is_admin: env("PYREAL_MAP_ADMIN").is_some(),
        era_id: match env("PYREAL_MAP_ERA").as_deref() {
            Some("launch") => EraId::Launch,
            Some("infiltration") => EraId::Infiltration,
            _ => EraId::Eor,
        },
        map_places: env("PYREAL_MAP_PLACES")
            .map(|f| Arc::from(std::fs::read_to_string(f).expect("the places document"))),
        coords,
        journal: pyreal_client_contract::journal::JournalView {
            pages: env("PYREAL_MAP_PAGE")
                .map(|v| {
                    let (at, name) = v.split_once(';').unwrap_or((&v, "A journal page"));
                    let (ns, ew) = pair(at.to_owned());
                    pyreal_client_contract::journal::JournalPage {
                        title: name.to_owned(),
                        page_number: 1,
                        ns,
                        ew,
                        location_set: true,
                        ..Default::default()
                    }
                })
                .into_iter()
                .collect(),
            loaded: true,
            ..Default::default()
        },
        ..GameState::default()
    };
    let scale: f32 = env("PYREAL_MAP_SCALE")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.8);
    let options = pyreal_horizon::options::HorizonOptions {
        scale: Some(scale),
        rynthsuite: env("PYREAL_MAP_RYNTHSUITE").is_some(),
        ..Default::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (2400.0, 1600.0),
    };
    h.frame(&state);
    if let Some(walk) = env("PYREAL_MAP_WALK") {
        let stops: Vec<(f64, f64)> = walk.split(';').map(|p| pair(p.to_owned())).collect();
        for leg in stops.windows(2) {
            let (a, b) = (leg[0], leg[1]);
            let far = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() * 240.0;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let steps = (far / 50.0).ceil().max(1.0) as u32;
            for i in 0..=steps {
                let t = f64::from(i) / f64::from(steps);
                state.here = Some((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
                h.frame(&state);
            }
        }
        if let [only] = stops.as_slice() {
            state.here = Some(*only);
            h.frame(&state);
        }
        println!(
            "walked: {} places found",
            h.ui.windows.discovery.own_finds().len()
        );
    }
    #[allow(clippy::cast_possible_truncation)]
    let size = env("PYREAL_MAP_SIZE")
        .map(pair)
        .map(|(w, h)| (w as f32, h as f32));
    h.ui.windows.sizes.give(WindowId::Map, size);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let start = std::time::Instant::now();
    while art.lookup(OVERVIEW_KEY).is_none() && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let view = &mut h.ui.windows.map_view;
    if let Some(at) = env("PYREAL_MAP_AT").map(pair) {
        view.centre = map_pixel(at.0, at.1);
    }
    view.zoom = env("PYREAL_MAP_ZOOM")
        .and_then(|z| z.parse().ok())
        .unwrap_or(1.0);
    if let Some(at) = env("PYREAL_MAP_LINK").map(pair) {
        view.centre = map_pixel(at.0, at.1);
        view.pin = Some((at, None));
    }
    let corpses = env("PYREAL_MAP_CORPSE").unwrap_or_default();
    for (ns, ew) in corpses.split_terminator(';').map(|c| pair(c.to_owned())) {
        let at = pyreal_horizon::ui::corpse::Corpse {
            ns,
            ew,
            in_dungeon: false,
            cell: None,
            z: None,
        };
        h.ui.windows.waypoints.corpse.mark(at, 0.0);
    }
    if let Some((ns, ew)) = env("PYREAL_MAP_WAYPOINT").map(pair) {
        let name = Some("Holtburg road".to_owned());
        h.ui.windows
            .waypoints
            .set(pyreal_horizon::ui::waypoint::Waypoint { ns, ew, name });
    }
    if env("PYREAL_MAP_SPAWNS").is_some() {
        spawn_regions(&mut h, env("PYREAL_MAP_AT").map_or((42.2, 33.8), pair));
    }
    for _ in 0..60 {
        h.frame(&state);
    }
    if let Some(at) = env("PYREAL_MAP_POINT").map(pair) {
        let area = h.ui.windows.map_picture.expect("the map's picture");
        let on = h.ui.windows.map_view.on_screen(area, map_pixel(at.0, at.1));
        h.move_to(on.0, on.1);
        for _ in 0..40 {
            h.frame(&state);
        }
    }
    // The right-click menu open on the place given.
    if let Some(at) = env("PYREAL_MAP_MENU").map(pair) {
        let area = h.ui.windows.map_picture.expect("the map's picture");
        let on = h.ui.windows.map_view.on_screen(area, map_pixel(at.0, at.1));
        h.move_to(on.0, on.1);
        h.frame(&state);
        h.input.pressed[1] = true;
        for _ in 0..3 {
            h.frame(&state);
        }
    }
    let name = env("PYREAL_MAP_NAME").unwrap_or_else(|| "map".to_owned());
    let window =
        h.ui.windows
            .rects(scale)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Map)
            .map(|(_, r)| {
                // Room for a tooltip past the window's right edge when the pointer rests on a place.
                let wide = if env("PYREAL_MAP_POINT").is_some() {
                    1.4
                } else {
                    1.0
                };
                pyreal_horizon::draw::Rect::new(r.x, r.y, r.w * wide, r.h)
            });
    let window = match env("PYREAL_MAP_PICTURE") {
        Some(_) => h.ui.windows.map_picture,
        None => window,
    };
    write_part(&dir.join(format!("{name}.png")), &h, &art, window);
}

/// Not a claim: the Map window at its own size, at its smallest, wide and short, narrow and tall,
/// and over most of the screen, at two interface scales, as `<PYREAL_UI_SHOTS>/size-<shape>-<scale>-<what>.png`: the World
/// tab whole and zoomed, with spawn regions listed, and the Dungeon tab in Holtburg Dungeon.
/// `PYREAL_MAP_ONLY` picks the pictures whose name holds it.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_map_window_at_its_sizes_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::map::OVERVIEW_KEY;
    use pyreal_horizon::ui::panels::sizes::least;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let only = env("PYREAL_MAP_ONLY").unwrap_or_default();
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let floors = pyreal_horizon::ui::dungeon::read_floors(&store, 0x01F6, 0x0100)
        .expect("Holtburg Dungeon's rooms");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    let (x, y, z) = floors.spot_in(0x0110).unwrap_or((50.0, -100.0, -12.0));
    let outside = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "test:1".into(),
        coords: Some((42.15, 33.5)),
        ..GameState::default()
    };
    let inside = GameState {
        in_dungeon: true,
        cell: Some(0x01F6_0110),
        local: Some((x, y, z + 0.5)),
        coords: None,
        ..outside.clone()
    };
    let (lw, lh) = least(WindowId::Map).expect("the Map is sized");
    let shapes = [
        ("own", None),
        ("least", Some((lw, lh))),
        ("wide", Some((1000.0, lh))),
        ("tall", Some((lw, 1000.0))),
        ("full", Some((1920.0, 1000.0))),
    ];
    for scale in [1.0, 1.5] {
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                pyreal_horizon::options::HorizonOptions {
                    scale: Some(scale),
                    rynthsuite: true,
                    ..Default::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            // Large enough to offer both scales.
            screen: (2880.0, 1620.0),
        };
        h.frame(&outside);
        h.ui.windows.open(WindowId::Map, 0.0);
        let start = std::time::Instant::now();
        while art.lookup(OVERVIEW_KEY).is_none() && start.elapsed().as_secs() < 60 {
            h.frame(&outside);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for (shape, size) in shapes {
            h.ui.windows.sizes.give(WindowId::Map, size);
            for what in ["world", "zoomed", "regions", "admin", "dungeon"] {
                let name = format!("size-{shape}-{scale}-{what}");
                if !name.contains(&only) {
                    continue;
                }
                let mut state = if what == "dungeon" {
                    inside.clone()
                } else {
                    outside.clone()
                };
                state.is_admin = what == "admin";
                h.ui.windows.map_view.zoom = if what == "zoomed" { 2.0 } else { 1.0 };
                h.ui.windows.monsters.picks.clear();
                if what == "regions" {
                    spawn_regions(&mut h, (42.2, 33.8));
                }
                let start = std::time::Instant::now();
                for _ in 0..40 {
                    h.frame(&state);
                }
                while what == "dungeon"
                    && h.ui.windows.dungeon.floors.is_none()
                    && start.elapsed().as_secs() < 60
                {
                    h.frame(&state);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                for _ in 0..if what == "dungeon" { 60 } else { 1 } {
                    h.frame(&state);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                let window =
                    h.ui.windows
                        .rects(scale)
                        .into_iter()
                        .find(|(id, _)| *id == WindowId::Map)
                        .map(|(_, r)| r);
                write_part(&dir.join(format!("{name}.png")), &h, &art, window);
            }
        }
    }
}

/// Spawn regions about `(ns, ew)` for the map instrument: monsters seen over wide and narrow
/// ground, one in two places, and a flower found twice; all but the Mosswart picked.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn spawn_regions(h: &mut Harness, (ns, ew): (f64, f64)) {
    use pyreal_horizon::ui::monsters::Monster;
    use pyreal_horizon::ui::spawns;
    use pyreal_primitives::num::math::{cosf, sinf};
    let (ns, ew) = (ns as f32, ew as f32);
    let mut seed = 7u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((seed >> 8) & 0xFFFF) as f32 / 65_535.0
    };
    let mut scatter = |at: (f32, f32), size: (f32, f32), n: u32| {
        let mut areas = Vec::new();
        for i in 0..n {
            let (a, r) = (next() * std::f32::consts::TAU, next().sqrt());
            let p = (at.0 + size.0 * r * sinf(a), at.1 + size.1 * r * cosf(a));
            spawns::record(&mut areas, p, 1_000 + u64::from(i), true, None);
        }
        areas
    };
    let monsters = [
        (
            "Drudge Skulker",
            scatter((ns + 0.35, ew + 0.3), (0.12, 0.25), 60),
        ),
        (
            "Mosswart Worshipper",
            scatter((ns - 0.3, ew - 0.1), (0.08, 0.08), 25),
        ),
        ("Young Banderling", {
            let mut a = scatter((ns + 0.1, ew - 0.45), (0.06, 0.1), 20);
            a.extend(scatter((ns - 0.25, ew + 0.4), (0.05, 0.05), 8));
            a
        }),
    ];
    for (name, regions) in monsters {
        let seen = regions.iter().map(|a| a.seen).sum();
        h.ui.windows.monsters.by_name.insert(
            name.to_lowercase(),
            Monster {
                name: name.into(),
                seen,
                regions,
                ..Monster::default()
            },
        );
    }
    let ground = &mut h.ui.windows.monsters.ground;
    let flower = (ns + 0.05, ew + 0.15);
    for (id, at) in [(1, flower), (2, (flower.0 + 0.02, flower.1 - 0.01))] {
        ground.follow(
            &[(pyreal_primitives::ObjectId(id), "Wild Flower", at)],
            1_000,
        );
        ground.follow(&[], 1_000);
    }
    let picks = &mut h.ui.windows.monsters.picks;
    for (name, thing) in [
        ("Drudge Skulker", false),
        ("Young Banderling", false),
        ("Wild Flower", true),
    ] {
        picks.add(name, thing).expect("room");
    }
}

/// Not a claim: an instrument that draws the Skills tab's two skill credit tooltips into
/// `<PYREAL_UI_SHOTS>/`: over Train with too few credits (`skill-credit-train-tip.png`) and over
/// the footer's Skill Credits (`skill-credit-footer-tip.png`). Set `PYREAL_MAP_DATS` for the
/// skills' icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_skill_credit_tooltips_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::game::{Modifiers, NextSkillCredit, Skill};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let skill = |id, name: &str, training, cost| Skill {
        name: name.into(),
        value: 10,
        modifiers: Modifiers::of(10, 10, 0),
        training,
        id,
        cost,
        cost_10: cost * 10,
        ..Skill::default()
    };
    // Level 30 on the end of retail's table: its next credit comes at level 32.
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        level: 30,
        skills: vec![
            skill(6, "Melee Defense", 3, 1_000),
            skill(15, "Magic Defense", 2, 800),
            skill(34, "Alchemy", 1, 6),
            skill(35, "Cooking", 1, 4),
        ],
        skill_credits: 3,
        next_skill_credit: NextSkillCredit::At {
            level: 32,
            credits: 1,
        },
        unassigned_xp: 50_000,
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    let snap = h.input.nav.last.clone();
    let bar = snap
        .tabs_in(snap.layers.len())
        .expect("the character window's tabs are noted");
    h.input.pad.tab_step = Some((bar, 1));
    settle(&mut h, &state);
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Character)
            .map(|(_, r)| Rect::new(r.x, r.y, r.w + 320.0, r.h + 120.0));
    let train = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| (r.w - 76.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .expect("a Train button");
    h.move_to(train.x + train.w / 2.0, train.y + train.h / 2.0);
    settle(&mut h, &state);
    write_part(&dir.join("skill-credit-train-tip.png"), &h, &art, window);
    // The footer's Skill Credits stand at the right of its rule.
    let rule = h
        .list
        .quads
        .iter()
        .find(|q| q.tex.is_none() && q.colour == 0x60C8_B27A && q.dst.h <= 2.0)
        .map(|q| q.dst)
        .expect("the footer's rule");
    for dy in (2..60).step_by(3) {
        #[allow(clippy::cast_precision_loss)]
        h.move_to(rule.right() - 30.0, rule.y + dy as f32);
        h.frame(&state);
        if h.ui.windows.tip().is_some() {
            break;
        }
    }
    settle(&mut h, &state);
    write_part(&dir.join("skill-credit-footer-tip.png"), &h, &art, window);
}

/// Not a claim: an instrument that draws the game windows' questions and lights, with the
/// interface's own art, into `<PYREAL_UI_SHOTS>/`: `train-question.png` (Train pressed on an
/// untrained skill), and the trade window with an offer changed since both accepted
/// (`trade-changed.png`), both accepted (`trade-accepted.png`) and nothing offered
/// (`trade-empty.png`).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_train_question_and_the_trade_lights_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{TradeRow, TradeView};
    use pyreal_horizon::ui::game::{Modifiers, Skill};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let harness = || Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let skill = |id, name: &str, training, cost| Skill {
        name: name.into(),
        value: 10,
        modifiers: Modifiers::of(10, 10, 0),
        training,
        id,
        cost,
        cost_10: cost * 10,
        ..Skill::default()
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        skills: vec![
            skill(6, "Melee Defense", 3, 1_000),
            skill(15, "Magic Defense", 2, 800),
            skill(34, "Alchemy", 1, 6),
            skill(35, "Cooking", 1, 4),
        ],
        skill_credits: 20,
        unassigned_xp: 50_000,
        ..GameState::default()
    };
    let mut h = harness();
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    let snap = h.input.nav.last.clone();
    let bar = snap
        .tabs_in(snap.layers.len())
        .expect("the character window's tabs are noted");
    h.input.pad.tab_step = Some((bar, 1));
    settle(&mut h, &state);
    let train = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|r| (r.w - 76.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .expect("a Train button");
    h.move_to(train.x + train.w / 2.0, train.y + train.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write(&dir.join("train-question.png"), &h, &art);

    let row = |n: u32, name: &str| TradeRow {
        item: pyreal_primitives::ObjectId(0x8000_0100 + n),
        name: name.into(),
        icon: None,
        count: if n == 3 { 5 } else { 1 },
    };
    let offer = |accepted, darkened, rows: bool| TradeView {
        open: true,
        partner_name: "Aldren".into(),
        self_rows: if rows {
            vec![row(1, "Sapphire")]
        } else {
            Vec::new()
        },
        partner_rows: if rows {
            vec![row(2, "Silver Sword"), row(3, "Pyreal Bar")]
        } else {
            Vec::new()
        },
        accepted,
        partner_accepted: accepted,
        acceptance_darkened: darkened,
        ..TradeView::default()
    };
    for (name, trade) in [
        ("trade-changed", offer(true, true, true)),
        ("trade-accepted", offer(true, false, true)),
        ("trade-empty", offer(false, false, false)),
    ] {
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            trade: Some(trade),
            ..GameState::default()
        };
        let mut h = harness();
        settle(&mut h, &state);
        let window =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Trade)
                .map(|(_, r)| r)
                .expect("the trade window");
        write_part(&dir.join(format!("{name}.png")), &h, &art, Some(window));
    }
}

/// Not a claim: three quest givers with their marks, one of them the selection with the pointer on
/// the target bar, into `<PYREAL_UI_SHOTS>/quest-marks.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_quest_marks_for_a_person_to_look_at() {
    use pyreal_client_model::server_feed::quest_givers::{QuestGiver, QuestMark};
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::game::{BlipKind, Nameplate, Relation, Target};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.options.scale = Some(1.0);
    let mid = h.screen.0 / 2.0;
    let id = |i: u32| ObjectId(0x7000_0010 + i);
    let name = |i: u32| ["Aun Laria", "Trader Boro", "Ulgrim"][i as usize].to_owned();
    let plates = (0u32..).zip([mid, mid - 220.0, mid + 220.0]);
    let nameplates = plates
        .map(|(i, x)| Nameplate {
            id: id(i),
            name: name(i),
            x,
            y: 330.0,
            kind: if i == 0 {
                BlipKind::Selected
            } else {
                BlipKind::Npc
            },
            selected: i == 0,
            bounds: Rect::new(x - 40.0, 330.0, 80.0, 200.0),
            distance: Some(12.0),
            nearness: 1.0,
        })
        .collect();
    let marks = [
        QuestMark::Available,
        QuestMark::InProgress,
        QuestMark::TurnIn,
    ];
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        server_id: Some("dreamweave".into()),
        target: Some(Target {
            id: id(0),
            name: name(0),
            relation: Relation::Npc,
            ..Target::default()
        }),
        nameplates,
        quest_givers: (0u32..)
            .zip(marks)
            .map(|(i, mark)| {
                let giver = QuestGiver {
                    mark,
                    title: "The Lost Ring".into(),
                    hint: "Find the ring in the mine.".into(),
                };
                (id(i), giver)
            })
            .collect(),
        ..GameState::default()
    };
    settle(&mut h, &state);
    let bar = h.ui.hud.target_debuff_rects(1, 1.0, h.screen)[0];
    h.move_to(bar.x + 60.0, bar.y - 14.0);
    settle(&mut h, &state);
    write(&dir.join("quest-marks.png"), &h, &art);
}

/// Not a claim: the names over a hall full of people, some with quest marks, fainter
/// behind the nearer ones, then with a quest giver's mark pointed at, into `<PYREAL_UI_SHOTS>/crowd.png` and `crowd-mark.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_crowds_names_for_a_person_to_look_at() {
    use pyreal_client_model::server_feed::quest_givers::{QuestGiver, QuestMark};
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::game::{BlipKind, Nameplate};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.options.scale = Some(1.0);
    let (none, doing, done) = (None, Some(QuestMark::InProgress), Some(QuestMark::TurnIn));
    // Each one's name, where its head is, how far off it is and its mark: the farthest first.
    let hall = [
        ("Renjiro the Tailor", 540.0, 330.0, 17.0, none),
        ("Thimolas", 555.0, 330.0, 16.8, none),
        ("Ilserian", 575.0, 330.0, 16.5, none),
        ("Nestor the Recollector", 640.0, 330.0, 16.0, none),
        ("Absalom Sigasfel", 762.0, 330.0, 15.5, none),
        ("Higashiyama Aiko", 862.0, 330.0, 15.2, done),
        ("Shun Amari", 960.0, 298.0, 15.0, none),
        ("Aluan the Elder Shaman", 1128.0, 298.0, 15.0, none),
        (
            "Vaelith the Omni-School Professor",
            1170.0,
            302.0,
            14.8,
            none,
        ),
        ("Iredanto", 1390.0, 330.0, 16.0, none),
        ("Agent of the Arcanum", 605.0, 410.0, 11.0, done),
        ("Rare Exchanger", 943.0, 415.0, 10.0, doing),
        ("Pagrok the Stone Collector", 1571.0, 338.0, 9.0, none),
        ("Ivory Crafter", 1211.0, 427.0, 9.5, doing),
        ("Collector", 1237.0, 472.0, 8.0, doing),
        ("Trophy Smith", 1719.0, 467.0, 8.0, none),
        (
            "Olthoi Hunter",
            1357.0,
            577.0,
            4.0,
            Some(QuestMark::Available),
        ),
    ];
    let id = |i: u32| ObjectId(0x7000_0010 + i);
    let giver = |mark| QuestGiver {
        mark,
        title: String::new(),
        hint: String::new(),
    };
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        server_id: Some("dreamweave".into()),
        nameplates: (0u32..)
            .zip(hall)
            .map(|(i, (name, x, y, distance, _))| Nameplate {
                id: id(i),
                name: name.into(),
                x,
                y,
                kind: BlipKind::Npc,
                selected: false,
                bounds: Rect::new(x - 40.0, y, 80.0, 200.0),
                distance: Some(distance),
                nearness: pyreal_horizon::state::nearness(distance, false),
            })
            .collect(),
        quest_givers: (0u32..)
            .zip(hall)
            .filter_map(|(i, h)| Some((id(i), giver(h.4?))))
            .collect(),
        ..GameState::default()
    };
    settle(&mut h, &state);
    write(&dir.join("crowd.png"), &h, &art);
    // The server names no quest: those the catalog has the giver give are listed.
    use pyreal_horizon::ui::panels::dreamweave::quests::{CatalogEntry, Status};
    let quests = &mut h.ui.windows.dreamweave.quests;
    for (title, started, complete) in [
        ("Empyrean Ice Propylaeum", false, false),
        ("Empyrean Fire Propylaeum", true, false),
        ("Empyrean Acid Propylaeum", true, true),
    ] {
        quests.catalog.entries.push(CatalogEntry {
            title: title.into(),
            giver: "Agent of the Arcanum".into(),
            giver_wcid: 12050,
            ..CatalogEntry::default()
        });
        quests.catalog.status.push(Some(Status {
            started,
            complete,
            eligible: true,
            ..Status::default()
        }));
    }
    h.move_to(605.0, 355.0);
    settle(&mut h, &state);
    write(&dir.join("crowd-mark.png"), &h, &art);
}

/// Not a claim: character select with a short name, a long one and one being deleted chosen in
/// turn, the pointer over Delete, and the boxes Enter and Delete ask, into
/// `<PYREAL_UI_SHOTS>/lobby-<what>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_character_select_for_a_person_to_look_at() {
    use pyreal_horizon::options::{HorizonOptions, StartScreen};
    use pyreal_horizon::ui::game::{CharacterEntry, ConnectPhase};
    use pyreal_horizon::ui::input::vk;
    use pyreal_horizon::ui::pregame::LobbyLayout;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let entry = |id: u32, name: &str, delete_seconds| CharacterEntry {
        id: ObjectId(0x5000_0000 + id),
        name: name.into(),
        delete_seconds,
    };
    let state = GameState {
        connected: true,
        connect_phase: ConnectPhase::Ready,
        host: "127.0.0.1:9000".into(),
        world: Some("Test".into()),
        characters: vec![
            entry(1, "Asheron", 0),
            entry(2, "Sir Bartholomew Longname-Fairweather", 0),
            entry(3, "Leaving", 600),
        ],
        character_slots: 11,
        wall: 1_795_000_000,
        ..GameState::default()
    };
    // As DreamWeave tells of its characters.
    let told = |id: u32, town: Option<&str>, days: Option<u64>, bonus_seconds, bonus_off| {
        let id = ObjectId(0x5000_0000 + id);
        let d = pyreal_client_contract::pregame::ServedDetails {
            id,
            heritage: 1,
            level: 126,
            town: town.map(str::to_owned),
            indoors: town.is_none(),
            last_played: days.map(|d| state.wall - d * 86_400 - 7_300),
            bonus_seconds,
            bonus_off,
            bonus_percent: 75,
        };
        (id, d)
    };
    let mut told_of = state.clone();
    told_of.character_details = [
        told(1, Some("Holtburg"), Some(0), 7_800, false),
        told(2, Some("Shoushi"), Some(12), 43_200, true),
        told(3, None, None, 60, false),
    ]
    .into();
    for (id, d) in &told_of.character_details {
        told_of.levels.insert(*id, d.level);
        told_of.heritages.insert(*id, d.heritage);
    }
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let options = HorizonOptions {
        screen: StartScreen::Lobby,
        ..HorizonOptions::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options.clone()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    settle(&mut h, &told_of);
    write(&dir.join("lobby-told-of.png"), &h, &art);
    // What a plugin that logged the last character out left: a short notice, and the longest one
    // under the longest name.
    let notice = |plugin: &str, text: &str| {
        Some(pyreal_client_contract::pregame::PluginNotice {
            plugin: plugin.into(),
            text: text.into(),
        })
    };
    let long = "Logged out after stopping: the last of the healing kits was used in the lower \
                halls, the corpse from the third death could not be reached, and no safe way back to town was found before the time lim\u{2026}";
    let mut noticed = told_of.clone();
    noticed.world_message = Some(
        "Welcome to Frostfell.\n\nThe server restarts on Sunday at 6 PM for about ten minutes."
            .into(),
    );
    for (what, left) in [
        (
            "short",
            notice("Tank", "Logged out after stopping: too many deaths"),
        ),
        (
            "long",
            notice("The Wandering Hunter's Companion, Second Edition", long),
        ),
    ] {
        noticed.plugin_notice = left;
        settle(&mut h, &noticed);
        write(&dir.join(format!("lobby-notice-{what}.png")), &h, &art);
    }
    noticed.plugin_notice = None;
    settle(&mut h, &noticed);
    write(&dir.join("lobby-notice-closed.png"), &h, &art);
    let layout = LobbyLayout::new((W as f32, H as f32), 1.0);
    for (i, what) in ["short", "long", "deleting"].into_iter().enumerate() {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), options.clone()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.frame(&state);
        for _ in 0..i {
            h.input.keys.push(vk::DOWN);
            h.frame(&state);
        }
        settle(&mut h, &state);
        write(&dir.join(format!("lobby-{what}.png")), &h, &art);
        let d = layout.delete;
        h.move_to(d.x + d.w / 2.0, d.y + d.h / 2.0);
        settle(&mut h, &state);
        write(&dir.join(format!("lobby-{what}-over-delete.png")), &h, &art);
        h.move_to(0.0, 0.0);
        if what != "deleting" {
            h.input.keys.push(vk::ENTER);
            settle(&mut h, &state);
            write(&dir.join(format!("lobby-{what}-enter.png")), &h, &art);
            h.input.keys.push(vk::ESCAPE);
            settle(&mut h, &state);
        }
        h.input.keys.push(vk::DELETE);
        settle(&mut h, &state);
        write(&dir.join(format!("lobby-{what}-delete.png")), &h, &art);
    }
}

/// Not a claim: an instrument that draws the windows a second set of window fixes touches, with
/// the interface's own art, into `<PYREAL_UI_SHOTS>/`: `skills-groups.png` (the four skill
/// groups), `shop-row-cost.png` (100 arrows chosen at a vendor), `allegiance-rank.png` (a rank a
/// spell raises) and `exp-cap.png` (the EXP bar at the level cap).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_skill_groups_shop_row_rank_and_exp_cap_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{AllegianceEntry, AllegianceRoster, ShopRow, ShopView};
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::game::{Modifiers, Skill};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let harness = || Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let window = |h: &Harness, id: WindowId| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map(|(_, r)| r)
            .expect("the window is open")
    };
    let in_world = || GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };

    // The skill groups.
    let skill = |id, name: &str, training, u: bool| Skill {
        name: name.into(),
        value: 10,
        modifiers: Modifiers::of(10, 10, 0),
        training,
        unusable: u,
        id,
        cost: if training == 1 { 6 } else { 1_000 },
        cost_10: 10_000,
        ..Skill::default()
    };
    let state = GameState {
        skills: vec![
            skill(6, "Melee Defense", 3, false),
            skill(15, "Magic Defense", 2, false),
            skill(24, "Run", 1, false),
            skill(22, "Jump", 1, false),
            skill(34, "Alchemy", 1, true),
            skill(33, "Life Magic", 1, true),
        ],
        skill_credits: 20,
        unassigned_xp: 50_000,
        ..in_world()
    };
    let mut h = harness();
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    let snap = h.input.nav.last.clone();
    let bar = snap
        .tabs_in(snap.layers.len())
        .expect("the character window's tabs are noted");
    h.input.pad.tab_step = Some((bar, 1));
    settle(&mut h, &state);
    let r = window(&h, WindowId::Character);
    write_part(&dir.join("skills-groups.png"), &h, &art, Some(r));

    // 100 arrows chosen at a vendor.
    let state = GameState {
        shop: Some(ShopView {
            open: true,
            stock: vec![ShopRow {
                item: pyreal_primitives::ObjectId(0x8000_0201),
                name: "Arrow".into(),
                plural_name: "Arrows".into(),
                amount: -1,
                obj_type: 0x100,
                max_stack_size: 250,
                price: 4,
                unit_value: 3,
                ..ShopRow::default()
            }],
            total_value: 12_000,
            type_filters: vec![("Missile Weapons", 0x100)],
            sell_rate_bits: 1.15f32.to_bits(),
            notes_cash_anywhere: true,
            ..ShopView::default()
        }),
        ..in_world()
    };
    let mut h = harness();
    settle(&mut h, &state);
    let r = window(&h, WindowId::Vendor);
    let row = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .find(|t| r.contains(t.x + 1.0, t.y + 1.0) && (t.h - 34.0).abs() < 0.5)
        .expect("the stock row");
    let click = |h: &mut Harness, at: Rect, shift: bool| {
        h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
        h.input.shift = shift;
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        h.input.shift = false;
    };
    click(&mut h, row, false);
    for _ in 0..10 {
        let plus = h
            .input
            .nav
            .last
            .targets
            .iter()
            .map(|t| t.rect)
            .filter(|t| (t.w - t.h).abs() < 0.5 && (t.h - 22.0).abs() < 0.5)
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .expect("the + button");
        click(&mut h, plus, true);
    }
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("shop-row-cost.png"), &h, &art, Some(r));

    // A vendor that takes coins instead of pyreals, a row chosen and one on the shopping list.
    let coin_row = |id: u32, name: &str, price: i32| ShopRow {
        item: pyreal_primitives::ObjectId(id),
        name: name.into(),
        amount: -1,
        obj_type: 0x2,
        max_stack_size: 1,
        price,
        unit_value: price,
        ..ShopRow::default()
    };
    let tunic = coin_row(0x8000_0301, "Gladiatorial Tunic", 25);
    let state = GameState {
        shop: Some(ShopView {
            open: true,
            stock: vec![
                tunic.clone(),
                coin_row(0x8000_0302, "Scroll of Colosseum Recall", 5),
                coin_row(0x8000_0303, "Gem of Knowledge (1M)", 1),
                coin_row(0x8000_0304, "Colosseum Backpack", 30),
                coin_row(0x8000_0305, "Gladiator's Defense Armor Augmentation", 15),
            ],
            buy_list: vec![ShopRow { amount: 1, ..tunic }],
            buy_items: 1,
            buy_transaction: 25,
            total_value: 1_033_306,
            currency: Some(pyreal_client_contract::view::ShopCurrency {
                wcid: 36_518,
                name: Some("Colosseum Coin".into()),
                plural_name: "Colosseum Coins".into(),
                held: 37,
            }),
            sell_rate_bits: 1.0f32.to_bits(),
            ..ShopView::default()
        }),
        ..in_world()
    };
    let mut h = harness();
    settle(&mut h, &state);
    let r = window(&h, WindowId::Vendor);
    let row = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|t| r.contains(t.x + 1.0, t.y + 1.0) && (t.h - 34.0).abs() < 0.5)
        .min_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)))
        .expect("the stock row");
    h.move_to(row.x + row.w / 2.0, row.y + row.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("shop-alternate-currency.png"), &h, &art, Some(r));

    // A rank a spell raises.
    let me = AllegianceEntry {
        id: pyreal_primitives::ObjectId(1),
        full_name: "Lord Tester".into(),
        logged_in: true,
        rank: 5,
        cp_tithed: 0,
        ..AllegianceEntry::default()
    };
    let state = GameState {
        player_id: Some(pyreal_primitives::ObjectId(1)),
        roster: AllegianceRoster {
            allegiance_name: "The Wanderers".into(),
            total_members: 12,
            total_vassals: 11,
            own_cp_tithed: 123_456,
            subject: Some(me.clone()),
            player_rank_quality: 6,
            monarch: Some(me),
            ..AllegianceRoster::default()
        },
        ..in_world()
    };
    let mut h = harness();
    h.frame(&state);
    h.ui.windows.open(WindowId::Allegiance, 0.0);
    settle(&mut h, &state);
    let r = window(&h, WindowId::Allegiance);
    write_part(&dir.join("allegiance-rank.png"), &h, &art, Some(r));

    // The EXP bar at the level cap.
    let state = GameState {
        level: 275,
        total_xp: 191_226_310_247,
        xp_this: Some(0),
        xp_next: Some(0),
        xp_capped: true,
        ..in_world()
    };
    let mut h = harness();
    settle(&mut h, &state);
    write_part(
        &dir.join("exp-cap.png"),
        &h,
        &art,
        Some(Rect::new(560.0, 1000.0, 800.0, 80.0)),
    );
}

/// Not a claim: an instrument that draws the Social window's Friends tab with fifteen friends
/// (`friends-15.png`) and the loot window over a chest of sixty items (`loot-60.png`), with the
/// interface's own art, into `<PYREAL_UI_SHOTS>/`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_fifteen_friends_and_a_chest_of_sixty_for_a_person_to_look_at() {
    use pyreal_client_contract::view::FriendEntry;
    use pyreal_horizon::ui::game::Item;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let harness = || Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let window = |h: &Harness, id: WindowId| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map(|(_, r)| r)
            .expect("the window is open")
    };
    let names = [
        "Aldren",
        "Brannoc",
        "Corvin",
        "Isolde",
        "Mirelle",
        "Seraphine",
        "Torvald",
        "Wynna",
        "Ashe",
        "Bryn",
        "Caddoc",
        "Delia",
        "Eadric",
        "Fenna",
        "Garrick",
    ];
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        friend_list: names
            .iter()
            .zip(0u32..)
            .map(|(n, i)| FriendEntry {
                id: ObjectId(0x5000_0100 + i),
                name: (*n).into(),
                online: i % 3 == 0,
            })
            .collect(),
        ..GameState::default()
    };
    let mut h = harness();
    h.frame(&state);
    h.ui.windows.open(WindowId::Social, 0.0);
    h.frame(&state);
    h.frame(&state);
    let snap = h.input.nav.last.clone();
    let bar = snap.tabs_in(snap.layers.len()).expect("the window's tabs");
    h.input.pad.tab_step = Some((bar, 1));
    settle(&mut h, &state);
    let r = window(&h, WindowId::Social);
    write_part(&dir.join("friends-15.png"), &h, &art, Some(r));

    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        loot: Some((
            ObjectId(0x7000_0001),
            "Chest".into(),
            (0..60u32)
                .map(|i| Item {
                    id: ObjectId(0x8000_0300 + i),
                    name: format!("Thing {i}"),
                    stack: Some(1),
                    ..Item::default()
                })
                .collect(),
        )),
        ..GameState::default()
    };
    let mut h = harness();
    settle(&mut h, &state);
    let r = window(&h, WindowId::Loot);
    write_part(&dir.join("loot-60.png"), &h, &art, Some(r));
}

/// Not a claim: the loot window over an empty wall hook, the same hook with a decoration on it,
/// a storage chest of five and a corpse of three, into `<PYREAL_UI_SHOTS>/loot-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_hook_a_storage_chest_and_a_corpse_in_the_loot_window_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::Item;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let things = |n: u32| -> Vec<Item> {
        (0..n)
            .map(|i| Item {
                id: ObjectId(0x8000_0300 + i),
                name: format!("Thing {i}"),
                stack: Some(1),
                ..Item::default()
            })
            .collect()
    };
    // The capacities the recorded hooks, storage chest and corpses carry.
    for (file, name, items, capacity) in [
        ("loot-hook-empty", "Wall Hook", 0, 1),
        ("loot-hook-full", "Wall Hook", 1, 1),
        ("loot-storage", "Storage", 5, 26),
        ("loot-corpse", "Corpse of Drudge Skulker", 3, 120),
    ] {
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            loot: Some((ObjectId(0x7000_0001), name.into(), things(items))),
            loot_capacity: Some(capacity),
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        settle(&mut h, &state);
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Loot)
                .map(|(_, r)| r)
                .expect("the loot window is open");
        write_part(&dir.join(format!("{file}.png")), &h, &art, Some(r));
    }
}

/// Not a claim: the loot window's pack column over a corpse holding no packs, two and eight, and
/// a chest with ten pack places, into `<PYREAL_UI_SHOTS>/loot-column-*.png`.
/// `PYREAL_LOOT_DATS` names a folder of retail data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_loot_window_s_pack_column_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_LOOT_DATS") {
        let store = pyreal_dat::RetailDatStore::open_dir(Path::new(&dats)).expect("the data files");
        art.set_ac_store(Arc::new(store));
    }
    const CONTAINER: u32 = 0x200;
    const CORPSE: u32 = 0x2000;
    let thing = |id: u32, name: &str, icon: u32, obj_type: u32| Item {
        id: ObjectId(id),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        decoration: Some(SlotDecoration {
            icon_id: icon,
            obj_type,
            stack_size: 1,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let pack = |i: u32| {
        let mut p = thing(
            0x8000_0400 + i,
            &format!("Pack {i}"),
            0x0600_1BAF,
            CONTAINER,
        );
        p.container = true;
        if let Some(d) = &mut p.decoration {
            d.is_container = true;
            d.items_capacity = 24;
        }
        (p, Vec::new())
    };
    // A corpse and a chest each say ten pack places, as the server's do.
    let look = |name: &str, bitfield: u32| Item {
        id: ObjectId(0x7000_0001),
        name: name.into(),
        container: true,
        decoration: Some(SlotDecoration {
            is_container: true,
            items_capacity: 120,
            containers_capacity: 10,
            obj_type: CONTAINER,
            bitfield,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    for (file, name, bitfield, packs) in [
        ("loot-column-corpse", "Corpse of Tusker Redeemer", CORPSE, 0),
        (
            "loot-column-corpse-2",
            "Corpse of Tusker Redeemer",
            CORPSE,
            2,
        ),
        (
            "loot-column-corpse-8",
            "Corpse of Tusker Redeemer",
            CORPSE,
            8,
        ),
        ("loot-column-chest", "Chest", 0, 0),
    ] {
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            loot: Some((
                ObjectId(0x7000_0001),
                name.into(),
                vec![
                    thing(0x8000_0301, "Sapphire", 0x0600_2C9B, 0x800),
                    thing(0x8000_0302, "Mace", 0x0600_1624, 0x1),
                    thing(0x8000_0303, "Bread", 0x0600_103F, 0x20),
                ],
            )),
            loot_look: Some(look(name, bitfield | 0x1)),
            loot_capacity: Some(120),
            loot_packs: (0..packs).map(pack).collect(),
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        settle(&mut h, &state);
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Loot)
                .map(|(_, r)| r)
                .expect("the loot window is open");
        write_part(&dir.join(format!("{file}.png")), &h, &art, Some(r));
    }
}

/// Not a claim: the loot window over a chest holding a Pack and a Sack, on the chest's own
/// slots and with the Sack open, into `<PYREAL_UI_SHOTS>/loot-chest-packs*.png`.
/// `PYREAL_LOOT_DATS` names a folder of retail data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_chest_holding_packs_in_the_loot_window_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{DropTarget, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_LOOT_DATS") {
        let store = pyreal_dat::RetailDatStore::open_dir(Path::new(&dats)).expect("the data files");
        art.set_ac_store(Arc::new(store));
    }
    let thing = |id: u32, name: &str, icon: u32, stack: u32, obj_type: u32| Item {
        id: ObjectId(id),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            icon_id: icon,
            obj_type,
            stack_size: stack,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    const CONTAINER: u32 = 0x200;
    let pack = |id: u32, name: &str, icon: u32| Item {
        container: true,
        decoration: Some(SlotDecoration {
            icon_id: icon,
            obj_type: CONTAINER,
            is_container: true,
            items_capacity: 24,
            ..SlotDecoration::default()
        }),
        ..thing(id, name, icon, 1, CONTAINER)
    };
    // The icons and item types the world's weenies carry.
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        loot: Some((
            ObjectId(0x7000_0001),
            "Chest".into(),
            vec![
                thing(0x8000_0301, "Pyreal", 0x0600_229F, 250, 0x40),
                thing(0x8000_0302, "Sapphire", 0x0600_2C9B, 1, 0x800),
                thing(0x8000_0303, "Mace", 0x0600_1624, 1, 0x1),
                thing(0x8000_0304, "Bread", 0x0600_103F, 3, 0x20),
                thing(0x8000_0305, "Mana Stone", 0x0600_32D0, 1, 0x8_0000),
            ],
        )),
        loot_look: Some(thing(0x7000_0001, "Chest", 0x0600_1022, 1, CONTAINER)),
        loot_capacity: Some(102),
        loot_packs: vec![
            (
                pack(0x8000_0310, "Pack", 0x0600_1BAF),
                vec![
                    thing(0x8000_0311, "Emerald", 0x0600_2CAB, 1, 0x800),
                    thing(0x8000_0312, "Dagger", 0x0600_15CB, 1, 0x1),
                ],
            ),
            (
                pack(0x8000_0320, "Sack", 0x0600_102C),
                vec![
                    thing(0x8000_0321, "Ruby", 0x0600_2C9A, 1, 0x800),
                    thing(
                        0x8000_0322,
                        "Peerless Healing Kit",
                        0x0600_32F3,
                        1,
                        0x10_0000,
                    ),
                    thing(0x8000_0323, "Apple", 0x0600_1049, 4, 0x20),
                ],
            ),
        ],
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let window = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Loot)
            .map(|(_, r)| r)
            .expect("the loot window is open")
    };
    settle(&mut h, &state);
    write_part(
        &dir.join("loot-chest-packs.png"),
        &h,
        &art,
        Some(window(&h)),
    );
    let sack =
        h.ui.drops
            .iter()
            .find(|(r, t)| {
                r.w < 60.0
                    && matches!(t, Some(Drop::Target(DropTarget::Container(id))) if *id == ObjectId(0x8000_0320))
            })
            .map(|(r, _)| *r)
            .expect("the Sack's tile");
    h.move_to(sack.x + sack.w / 2.0, sack.y + sack.h / 2.0);
    h.input.down[0] = true;
    h.input.pressed[0] = true;
    h.frame(&state);
    h.input.down[0] = false;
    h.input.released[0] = true;
    h.frame(&state);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("loot-chest-packs-sack.png"),
        &h,
        &art,
        Some(window(&h)),
    );
}

/// Not a claim: the log window and its input line in each of its states, Classic and Modern,
/// into `<PYREAL_UI_SHOTS>/chat-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_chat_line_s_states_for_a_person_to_look_at() {
    use pyreal_client_contract::chat::mainchat::ChatFocusView;
    use pyreal_horizon::ui::chat::ChatStyle;
    use pyreal_horizon::ui::game::ChatLine;
    use pyreal_horizon::ui::input::vk;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let harness = |style| Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                chat_style: style,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let mut focus = ChatFocusView {
        focus: 1,
        ..ChatFocusView::default()
    };
    for f in [1, 3, 7, 8, 9] {
        focus.enabled[f] = true;
        focus.selectable[f] = true;
    }
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        chat_focus: focus,
        ..GameState::default()
    };
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    state.reply_targets.last_teller = Some("Alba".into());
    state.reply_targets.recent = vec![
        "Alba".into(),
        "Sir Borin of Rithwic".into(),
        "Kaelis".into(),
    ];
    let line = |chat_type, text: &str| ChatLine {
        chat_type,
        text: text.into(),
        window: 0,
    };
    let lines = vec![
        line(2, "<Tell:IIDString:1342177283:Borin>Borin<\\Tell> says, \"Anyone heading to the Shoushi drudges?\""),
        line(19, "[Fellowship] <Tell:IIDString:1342177284:Mira>Mira<\\Tell> says, \"Healing up, one sec\""),
        line(21, "You hit the drudge prowler for 12 points of slashing damage!"),
        line(21, "The drudge prowler misses you."),
        line(3, "<Tell:IIDString:1342177282:Alba>Alba<\\Tell> tells you, \"Yes, 40k each. Where are you?\""),
        line(4, "You tell Kaelis, \"On my way to Holtburg\""),
    ];
    let shot = |h: &mut Harness, state: &GameState, name: &str| {
        h.frame(state);
        let d = h.ui.hud.log.dock;
        let part =
            pyreal_horizon::draw::Rect::new(d.x - 12.0, d.y - 250.0, d.w + 24.0, d.h + 262.0);
        write_part(&dir.join(format!("chat-{name}.png")), h, &art, Some(part));
    };
    let open = |h: &mut Harness, state: &GameState| {
        h.input.keys.push(vk::ENTER);
        h.input
            .actions
            .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
        h.frame(state);
    };
    let typed = |h: &mut Harness, state: &GameState, text: &str| {
        h.input.chars = text.chars().collect();
        h.frame(state);
    };
    for (style, word) in [
        (ChatStyle::Classic, "classic"),
        (ChatStyle::Modern, "modern"),
    ] {
        let mut h = harness(style);
        h.frame(&state);
        state.new_chat.clone_from(&lines);
        h.frame(&state);
        state.new_chat.clear();
        settle(&mut h, &state);
        open(&mut h, &state);
        typed(
            &mut h,
            &state,
            "/t Alba, are you still selling those scarabs?",
        );
        shot(&mut h, &state, &format!("{word}-tell"));
        h.input.keys.push(vk::ESCAPE);
        h.frame(&state);
        // Closed, the bar shows the draft the game keeps.
        state.chat_draft = if style == ChatStyle::Modern {
            "@tell Alba, are you still selling those scarabs?".into()
        } else {
            "/t Alba, are you still selling those scarabs?".into()
        };
        h.input.mouse = (0.0, 0.0);
        shot(&mut h, &state, &format!("{word}-closed"));
        state.chat_draft.clear();
        let mut h = harness(style);
        h.frame(&state);
        state.new_chat.clone_from(&lines);
        h.frame(&state);
        state.new_chat.clear();
        settle(&mut h, &state);
        open(&mut h, &state);
        typed(&mut h, &state, "/t Al");
        shot(&mut h, &state, &format!("{word}-name"));
        typed(&mut h, &state, "ba,");
        if style == ChatStyle::Modern {
            let chip = h.ui.hud.log.control("Chat Destination").expect("the chip");
            h.input.mouse = (chip.x + chip.w / 2.0, chip.y + chip.h / 2.0);
            h.input.pressed[0] = true;
            h.frame(&state);
            h.input.pressed[0] = false;
            shot(&mut h, &state, "modern-menu");
            h.input.mouse = (0.0, 0.0);
            h.input.keys.push(vk::ESCAPE);
            h.frame(&state);
            h.input.keys.push(vk::BACK);
            shot(&mut h, &state, "modern-backspace");
            h.input.keys.push(vk::ESCAPE);
            h.frame(&state);
            let main = h.ui.hud.log.control("Main").expect("the main tab");
            h.input.mouse = (main.x + main.w / 2.0, main.y + main.h / 2.0);
            h.input.pressed[0] = true;
            h.frame(&state);
            h.input.pressed[0] = false;
            h.frame(&state);
            let name = h.ui.hud.log.control("Name: Mira").expect("Mira's name");
            h.input.mouse = (name.x + name.w / 2.0, name.y + name.h / 2.0);
            h.input.pressed[1] = true;
            h.frame(&state);
            h.input.pressed[1] = false;
            shot(&mut h, &state, "modern-name-menu");
            // A press away from the menu closes it.
            h.input.released[1] = true;
            h.frame(&state);
            h.input.mouse = (W as f32 / 2.0, 100.0);
            h.input.pressed[0] = true;
            h.frame(&state);
            h.input.pressed[0] = false;
            h.frame(&state);
            // A tab's menu, opened by a right click on it.
            let combat = h.ui.hud.log.control("Combat").expect("the Combat tab");
            h.input.mouse = (combat.x + combat.w / 2.0, combat.y + combat.h / 2.0);
            h.input.pressed[1] = true;
            h.frame(&state);
            h.input.pressed[1] = false;
            h.frame(&state);
            let d = h.ui.hud.log.dock;
            let part =
                pyreal_horizon::draw::Rect::new(d.x - 12.0, d.y - 330.0, d.w + 24.0, d.h + 342.0);
            write_part(&dir.join("chat-tab-menu.png"), &h, &art, Some(part));
            h.input.released[1] = true;
            h.frame(&state);
            h.input.mouse = (W as f32 / 2.0, 100.0);
            h.input.pressed[0] = true;
            h.frame(&state);
            h.input.pressed[0] = false;
            h.frame(&state);
            // Combat and Fellowship in a window of their own over the docked one.
            let w = h.ui.hud.log.tabs.move_to(2, None).expect("a window");
            h.ui.hud.log.tabs.move_to(4, Some(w));
            settle(&mut h, &state);
            let d = h.ui.hud.log.dock;
            let part =
                pyreal_horizon::draw::Rect::new(d.x - 12.0, d.y - 900.0, d.w + 24.0, d.h + 912.0);
            write_part(&dir.join("chat-popped.png"), &h, &art, Some(part));
        }
    }
    // The log with its timestamps, a line that mentions the player highlighted, and larger text.
    let mut h = harness(ChatStyle::Modern);
    h.ui.options.chat_look.timestamps = pyreal_horizon::chat_settings::Timestamps::Minutes;
    h.ui.options.chat_look.text_size = 14.0;
    state.wall = 20_781 * 86_400 + 14 * 3600 + 5 * 60;
    h.frame(&state);
    state.new_chat.clone_from(&lines);
    state.new_chat.push(line(
        19,
        "[Fellowship] <Tell:IIDString:1342177284:Mira>Mira<\\Tell> says, \"Tester, need a heal?\"",
    ));
    h.frame(&state);
    state.new_chat.clear();
    settle(&mut h, &state);
    shot(&mut h, &state, "settings-look");
    // A right click on a line: what can be done with it and with lines like it, Move Them To open.
    let mut h = harness(ChatStyle::Modern);
    h.frame(&state);
    state.new_chat = vec![line(
        0,
        "You obtain 12 granite (workmanship 7.00) using your knowledge of Salvaging.",
    )];
    h.frame(&state);
    state.new_chat.clear();
    settle(&mut h, &state);
    let d = h.ui.hud.log.dock;
    for dy in [60.0, 70.0, 80.0, 90.0] {
        h.input.mouse = (d.x + 60.0, d.bottom() - dy);
        h.input.pressed[1] = true;
        h.frame(&state);
        h.input.pressed[1] = false;
        h.input.released[1] = true;
        h.frame(&state);
        h.input.released[1] = false;
        if h.ui.hud.log.control("Copy Line").is_some() {
            break;
        }
    }
    if let Some(r) = h.ui.hud.log.control("Move Them To") {
        h.input.mouse = (r.x + 10.0, r.y + r.h / 2.0);
        h.input.pressed[0] = true;
        h.input.down[0] = true;
        h.frame(&state);
        h.input.pressed[0] = false;
        h.input.down[0] = false;
        h.input.released[0] = true;
        h.frame(&state);
        h.input.released[0] = false;
        h.frame(&state);
    }
    let part = pyreal_horizon::draw::Rect::new(d.x - 12.0, d.y - 420.0, d.w + 24.0, d.h + 432.0);
    write_part(&dir.join("chat-line-menu.png"), &h, &art, Some(part));
}

/// Not a claim: the destinations' menu with a creature selected, Classic and Modern, a long name
/// and a short one, at 100% and 200%, the pointer on Chat and then on the selected creature's row,
/// into `<PYREAL_UI_SHOTS>/chat-destinations-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_chat_destinations_with_a_selected_creature_for_a_person_to_look_at() {
    use pyreal_client_contract::chat::mainchat::{ChatFocusView, SpeakableTarget};
    use pyreal_horizon::ui::chat::ChatStyle;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    for (style, word) in [
        (ChatStyle::Classic, "classic"),
        (ChatStyle::Modern, "modern"),
    ] {
        for (name, short) in [
            ("Professor of Creature Magic", "long"),
            ("Ana", "short"),
            (
                "Archmage Ulgrim the Unnamed, Keeper of the Lost Tomes of Fenmalain",
                "longest",
            ),
        ] {
            for (scale, times) in [(1.0_f32, "1x"), (2.0, "2x")] {
                let mut h = Harness {
                    ui: HorizonUi::new(
                        Arc::clone(&art),
                        pyreal_horizon::options::HorizonOptions {
                            chat_style: style,
                            scale: Some(scale),
                            ..Default::default()
                        },
                    ),
                    list: DrawList::default(),
                    input: InputFrame::default(),
                    // 200% needs a window large enough to offer it.
                    screen: (W as f32 * scale, H as f32 * scale),
                };
                let mut focus = ChatFocusView {
                    focus: 1,
                    target: Some(SpeakableTarget {
                        id: 0x8000_0123,
                        name: name.into(),
                        talkable: true,
                        squelched: false,
                    }),
                    ..ChatFocusView::default()
                };
                for f in [1, 2, 7, 8, 9, 10, 11, 12] {
                    focus.enabled[f] = true;
                    focus.selectable[f] = true;
                }
                let state = GameState {
                    in_world: true,
                    name: "Tester".into(),
                    chat_focus: focus,
                    ..GameState::default()
                };
                settle(&mut h, &state);
                let chip = h.ui.hud.log.control("Chat Destination").expect("the chip");
                h.input.mouse = (chip.x + chip.w / 2.0, chip.y + chip.h / 2.0);
                h.input.pressed[0] = true;
                h.frame(&state);
                h.input.pressed[0] = false;
                h.frame(&state);
                for (row, over) in [("Chat", "chat"), ("Selected", "selected")] {
                    let r =
                        h.ui.hud
                            .log
                            .menu_control(row)
                            .or_else(|| {
                                let menu = h.ui.hud.log.menu_rect()?;
                                let k = scale * 22.0;
                                // The selected creature's row is the second.
                                Some(pyreal_horizon::draw::Rect::new(
                                    menu.x,
                                    menu.y + 10.0 * scale + k,
                                    menu.w,
                                    k,
                                ))
                            })
                            .expect("the row");
                    h.input.mouse = (r.x + 30.0 * scale, r.y + r.h / 2.0);
                    settle(&mut h, &state);
                    let menu = h.ui.hud.log.menu_rect().expect("the menu is open");
                    let part = pyreal_horizon::draw::Rect::new(
                        menu.x - 12.0,
                        menu.y - 12.0,
                        (menu.w + 520.0 * scale).min(h.screen.0 - menu.x + 12.0),
                        menu.h + 80.0 * scale,
                    );
                    write_part(
                        &dir.join(format!(
                            "chat-destinations-{word}-{short}-{times}-{over}.png",
                        )),
                        &h,
                        &art,
                        Some(part),
                    );
                }
            }
        }
    }
}

/// Not a claim: the Journal window's three tabs (`journal-contracts.png`, `journal-notebook.png`,
/// `journal-timers.png`) into `<PYREAL_UI_SHOTS>/`, and with `PYREAL_MAP_DATS` the map with the
/// journal's pages on it (`journal-map.png`).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
#[allow(clippy::too_many_lines)]
fn draw_the_journal_for_a_person_to_look_at() {
    use pyreal_client_contract::journal::{HeardTimer, JournalPage, JournalView, QuestTimerView};
    use pyreal_client_contract::view::ContractEntry;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let wall = 1_763_380_800; // 17 Nov 2025.
    let page = |n: u32, label: &str, title: &str, notes: &str| JournalPage {
        label: label.into(),
        title: title.into(),
        notes: notes.into(),
        page_number: n,
        made: wall - 3 * 86_400,
        edited: wall - 600,
        ..JournalPage::default()
    };
    let clock = 10_000.0;
    let mut pages = vec![
        page(1, "Timer", "Aerbax's Defeat", "Can repeat every 20 hours."),
        page(
            2,
            "Quest, Al-Arqas",
            "Gharu'ndim relics",
            "Bring the three relics to Ayn Tayan in Al-Arqas.\nOne is in the Mite Maze at 40.4N, 39.5W, one is sold by the Gharu'ndim trader.\nThird: ask the Archmage.",
        ),
        page(3, "Loot", "Mana forge keys", "Keys sell for 5,000 at the Shopkeep."),
        page(4, "Advocate", "To Fort Tethana (1/2)", "Step to the Portal to Town Network.\nSigned, Tamsin of Holtburg."),
        page(5, "Advocate", "To Fort Tethana (2/2)", "Take the portal to Fort Tethana.\nSigned, Tamsin of Holtburg."),
    ];
    pages[0].timer_running = true;
    pages[0].timer_stamp = clock - 30.0;
    pages[1].timer_running = true;
    pages[1].timer_stamp = clock + 3.0 * 3_600.0 + 12.0 * 60.0;
    pages[1].hours = 20;
    for (i, (ns, ew)) in [(1, (-31.4, 13.2)), (3, (42.3, -33.3)), (4, (40.1, -42.9))] {
        pages[i].location_set = true;
        pages[i].ns = ns;
        pages[i].ew = ew;
    }
    pages[3].from = "~Advocate Tamsin".into();
    pages[4].from = "~Advocate Tamsin".into();
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        clock,
        wall,
        contracts: vec![ContractEntry {
            contract_id: 1,
            name: "Hunting Aun Ralirea".into(),
            status: "In Progress".into(),
            description: "Slay the Aun Ralirea in the Ruins of Ahurenga.".into(),
            contact: "Ralirea Scout".into(),
            timed: "Timed: 2h 5m".into(),
            repeat_remaining: Some(2.0 * 3_600.0 + 5.0 * 60.0),
            ..ContractEntry::default()
        }],
        journal: JournalView {
            draft: pages[1].clone(),
            pages,
            current_page: 2,
            loaded: true,
            quests_known: true,
            since: 0.0,
            quests: vec![QuestTimerView {
                name: "colosseumwins".into(),
                title: "Colosseum".into(),
                min_delta: 72_000,
                ready_at: Some(clock + 19.0 * 3_600.0 + 40.0 * 60.0),
                ..QuestTimerView::default()
            }],
            heard: vec![HeardTimer {
                title: "Quest from Ayn Tayan".into(),
                ready_at: clock + 6.0 * 86_400.0 + 4.0 * 3_600.0,
                seconds: 0,
            }],
            ..JournalView::default()
        },
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Journal, -1.0);
    h.frame(&state);
    settle(&mut h, &state);
    let window = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Journal)
            .map(|(_, r)| r)
    };
    for name in ["journal-contracts", "journal-notebook", "journal-timers"] {
        if name != "journal-contracts" {
            h.frame(&state);
            let snap = h.input.nav.last.clone();
            let bar = snap
                .tabs_in(snap.layers.len())
                .expect("the journal window's tabs are noted");
            h.input.pad.tab_step = Some((bar, 1));
            settle(&mut h, &state);
        }
        let r = window(&h);
        write_part(&dir.join(format!("{name}.png")), &h, &art, r);
    }
    // On a world that sends no quest timers: Ask the World, after the world answered quietly.
    {
        let mut asked = state.clone();
        asked.journal.quests_known = false;
        let quests = std::mem::take(&mut asked.journal.quests);
        h.ui.windows.asked_quests = quests;
        h.ui.windows.asked_note = Some("Asked at 14:06. Nothing was added to your chat.".into());
        settle(&mut h, &asked);
        let r = window(&h);
        write_part(&dir.join("journal-timers-asked.png"), &h, &art, r);
        h.ui.windows.asked_quests.clear();
        h.ui.windows.asked_note = None;
    }
    let Some(dats) = env("PYREAL_MAP_DATS") else {
        return;
    };
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::map::{map_pixel, OVERVIEW_KEY};
    let dats = std::path::PathBuf::from(dats);
    let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
    art.set_ac_store(Arc::new(store));
    let state = GameState {
        is_admin: env("PYREAL_UI_ADMIN").is_some(),
        coords: env("PYREAL_UI_ADMIN").map(|_| (40.9, -37.6)),
        ..state
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (2000.0, 1500.0),
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(&state);
    let start = std::time::Instant::now();
    while art.lookup(OVERVIEW_KEY).is_none() && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.ui.windows
        .waypoints
        .set(pyreal_horizon::ui::waypoint::Waypoint {
            ns: 42.3,
            ew: -33.3,
            name: Some("To Fort Tethana (1/2)".into()),
        });
    h.ui.windows.map_view.centre = map_pixel(41.0, -38.0);
    h.ui.windows.map_view.zoom = 3.0;
    let pin = ((40.4, -39.5), Some("Gharu'ndim relics".to_owned()));
    h.ui.windows.map_view.pin = Some(pin.clone());
    h.ui.windows.map_view.offer = Some(pin);
    for _ in 0..60 {
        h.frame(&state);
    }
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Map)
            .map(|(_, r)| r);
    write_part(&dir.join("journal-map.png"), &h, &art, r);
}

/// Not a claim: the Journal's Contracts tab with four contracts and the second chosen
/// (`contracts.png`), the pointer on its first place (`contracts-place.png`) and with none held
/// (`contracts-none.png`), into `<PYREAL_UI_SHOTS>/`. With `PYREAL_TEST_DAT_DIR` the game's own
/// pictures are drawn too.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_contracts_tab_for_a_person_to_look_at() {
    use pyreal_client_contract::view::ContractEntry;
    use pyreal_horizon::art::AcArt as _;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = env("PYREAL_TEST_DAT_DIR") {
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let contract = |id: u32, name: &str, status: &str| ContractEntry {
        contract_id: id,
        name: name.into(),
        status: status.into(),
        timed: "None".into(),
        ..ContractEntry::default()
    };
    let mut contracts = vec![
        contract(1, "Hunting Aun Ralirea", "In Progress"),
        contract(5, "Reign of Terror", "Ready to turn in"),
        contract(6, "Glenden Wood Invasion (Low)", "Available in 14h 2m"),
        contract(9, "The Shadows of Bitter Winter", "Not started"),
    ];
    contracts[1].description =
        "The Shadow Lugians have taken the hill east of Holtburg. Drive them \
        off and bring word to the Sentry who sent you."
            .into();
    contracts[1].contact = "Holtburg Sentry".into();
    contracts[1].contact_location = Some("42.2N, 33.6E".into());
    contracts[1].area_location = Some("41.4N, 35.0E".into());
    contracts[1].contact_at = Some((42.2, 33.6));
    contracts[1].area_at = Some((41.4, 35.0));
    contracts[1].timed = "1h 12m".into();
    contracts[0].contact = "Ralirea Scout".into();
    contracts[0].contact_location = Some("Indoors".into());
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        contracts,
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Journal, -1.0);
    settle(&mut h, &state);
    let window = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Journal)
            .map(|(_, r)| r)
            .expect("the Journal is open")
    };
    let w = window(&h);
    let body = pyreal_horizon::draw::Rect::new(
        w.x + 12.0,
        w.y + pyreal_horizon::ui::kit::BODY_TOP,
        w.w - 24.0,
        w.h - pyreal_horizon::ui::kit::BODY_TOP - 10.0,
    );
    // The second row.
    h.move_to(body.x + 40.0, body.y + 34.0 + 42.0 + 20.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    settle(&mut h, &state);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("contracts.png"), &h, &art, Some(window(&h)));
    if let Some(place) = h.ui.windows.contract_places.first().map(|(r, _)| *r) {
        h.move_to(place.x + place.w / 2.0, place.y + place.h / 2.0);
        settle(&mut h, &state);
        write_part(&dir.join("contracts-place.png"), &h, &art, Some(window(&h)));
    }
    h.move_to(0.0, 0.0);
    let none = GameState {
        contracts: Vec::new(),
        ..state
    };
    settle(&mut h, &none);
    write_part(&dir.join("contracts-none.png"), &h, &art, Some(window(&h)));
}

/// Not a claim: the Journal's Exploration tab with 37 markers found, its list of those not found on
/// the way to one, and a world that has not told its finds, into `<PYREAL_UI_SHOTS>/exploration-<name>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_exploration_tab_for_a_person_to_look_at() {
    use self::panes::exploration::{journey, marker, told, world};
    use pyreal_horizon::ui::panels::JournalTab;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let known = told(
        world(),
        &[
            ("explorationmarkersfoundingroupa", 0b11_1010_0111, 1023),
            ("explorationmarkersfoundingroupb", 0b01_1000_1011, 1023),
            ("explorationmarkersfoundingroupc", 0b11_0111_0100, 1023),
            ("explorationmarkersfoundingroupe", 0b10_0000_0101, 1023),
            ("explorationmarkersfoundingroupf", 0b00_1000_0101, 1023),
            ("explorationmarkersfoundingroupg", 0b00_0101_0101, 1023),
            ("explorationmarkersfoundingrouph", 0b01_0001_0100, 1023),
            ("explorationmarkersfoundingroupi", 0b00_0100_0111, 1023),
            ("explorationmarkersfoundingroupj", 0b10_0000_1000, 1023),
            ("explorationmarkersfound", 37, 100),
            ("explorationmarkersgroups", 0b111, 1023),
            ("foundseanthespeedy", 1, 1),
        ],
    );
    for (name, state, view) in [
        ("all", &known, "All"),
        ("not-found", &known, "Not Found"),
        ("not-told", &world(), "All"),
    ] {
        let mut h = Harness::with_built_in_art();
        h.ui = HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                scale: Some(1.5),
                ..Default::default()
            },
        );
        h.screen = (2560.0, 1440.0);
        h.frame(state);
        h.ui.windows.open(WindowId::Journal, -1.0);
        journey(&mut h, marker("Mite Bunker"), name == "not-found");
        h.ui.windows.show_journal_tab(JournalTab::Exploration);
        settle(&mut h, state);
        let parts = h.ui.windows.exploration_parts();
        let (_, b) = parts.iter().find(|(n, _)| n == view).expect("the view");
        h.move_to(b.x + b.w / 2.0, b.y + b.h / 2.0);
        h.frame(state);
        h.press();
        h.frame(state);
        h.release();
        if name == "all" {
            // The Sort By list open, the rows in the order of their levels.
            for off in [0.0, 2.2, 0.0] {
                let parts = h.ui.windows.exploration_parts();
                let sort = parts.iter().find(|(n, _)| n.starts_with("Sorted by"));
                let b = sort.expect("the order's box").1;
                h.move_to(b.x + b.w / 2.0, b.y + b.h * (0.5 + off));
                h.frame(state);
                h.press();
                h.frame(state);
                h.release();
                h.frame(state);
            }
        }
        h.move_to(0.0, 0.0);
        settle(&mut h, state);
        let k = h.ui.layout_scale(h.screen);
        let r = h.ui.windows.rects(k).into_iter();
        let r = r
            .filter(|(id, _)| *id == WindowId::Journal)
            .map(|(_, r)| r)
            .next();
        write_part(&dir.join(format!("exploration-{name}.png")), &h, &art, r);
    }
}

/// Not a claim: the Journal's Timers tab as in the developer's report (long names, 54 quests, 8
/// kill tasks, Refresh waiting) on a short screen and at each interface scale, into
/// `<PYREAL_UI_SHOTS>/timers-<scale>.png`, and with the pointer on a cut name `timers-<scale>-tip.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_timers_tab_at_each_scale_for_a_person_to_look_at() {
    use pyreal_horizon::options::HorizonOptions;
    use pyreal_horizon::ui::panels::JournalTab;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    use crate::windows as panels;
    let state = panels::quest_timers::like_the_report();
    let screens = [
        ("short", (1440.0, 810.0), None),
        ("100", (1920.0, 1080.0), Some(1.0)),
        ("150", (2560.0, 1440.0), Some(1.5)),
        ("200", (2880.0, 1800.0), Some(2.0)),
        ("300", (4320.0, 2700.0), Some(3.0)),
    ];
    for (name, screen, scale) in screens {
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                HorizonOptions {
                    scale,
                    ..HorizonOptions::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen,
        };
        h.ui.windows.open(WindowId::Journal, -1.0);
        h.ui.windows.show_journal_tab(JournalTab::Timers);
        settle(&mut h, &state);
        let k = h.ui.layout_scale(screen);
        let r =
            h.ui.windows
                .rects(k)
                .into_iter()
                .find(|(id, _)| *id == WindowId::Journal)
                .map(|(_, r)| r)
                .expect("the Journal is open");
        // Refresh pressed, so the tab counts down to the next.
        h.move_to(r.right() - 58.0 * k, r.y + 78.0 * k);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.move_to(0.0, 0.0);
        settle(&mut h, &state);
        write_part(&dir.join(format!("timers-{name}.png")), &h, &art, Some(r));
        // The pointer on the cut name, whose tooltip shows it whole.
        let mut y = r.y + 100.0 * k;
        while y < r.bottom() && h.ui.windows.tip().is_none() {
            h.move_to(r.x + 60.0 * k, y);
            h.frame(&state);
            y += 4.0 * k;
        }
        if h.ui.windows.tip().is_some() {
            let tip = pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 200.0 * k, r.h);
            write_part(
                &dir.join(format!("timers-{name}-tip.png")),
                &h,
                &art,
                Some(tip),
            );
        }
    }
}

/// Not a claim: each window with a row of tabs, one at a time, and the chat window, at
/// `PYREAL_UI_SCALE` (default 1), into `<PYREAL_UI_SHOTS>/tabs-<window>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_each_row_of_tabs_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let step: f32 = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let mut state = GameState::preview();
    state.in_world = true;
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    let windows = [
        (WindowId::Options, "settings"),
        (WindowId::Character, "character"),
        (WindowId::Journal, "journal"),
        (WindowId::Social, "social"),
        (WindowId::Actions, "actions"),
        (WindowId::Map, "map"),
        (WindowId::BugReport, "bug-report"),
    ];
    let windows = windows
        .into_iter()
        .map(|(w, n)| (Some(w), n))
        .chain([(None, "chat")]);
    for (id, name) in windows {
        let mut h = Harness::with_built_in_art();
        h.ui.options.scale = Some(step);
        h.screen = if step > 1.0 {
            (2560.0, 1440.0)
        } else {
            (1920.0, 1080.0)
        };
        let art = h.ui.art.clone();
        h.frame(&state);
        state.new_chat = GameState::preview().new_chat;
        h.frame(&state);
        state.new_chat.clear();
        if let Some(id) = id {
            h.ui.windows.open(id, -1.0);
        }
        // Interface: a page whose rows show without a server.
        h.ui.windows.options_page.tab = 2;
        settle(&mut h, &state);
        let k = h.ui.layout_scale(h.screen);
        let r = match id {
            Some(id) => {
                let Some((_, r)) = h.ui.windows.rects(k).into_iter().find(|(w, _)| *w == id) else {
                    eprintln!("{name}: not open");
                    continue;
                };
                r
            }
            None => {
                let d = h.ui.hud.log.dock;
                pyreal_horizon::draw::Rect::new(d.x, d.y - 34.0 * k, d.w, d.h + 34.0 * k)
            }
        };
        let part = pyreal_horizon::draw::Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0);
        write_part(&dir.join(format!("tabs-{name}.png")), &h, &art, Some(part));
    }
}

/// Not a claim: item details on hover over the inventory, alone, beside the worn helm, with the
/// worn helm's appraisal failed and with a spell on it, and a coat beside the three pieces it
/// would replace, into `<PYREAL_UI_SHOTS>/item-details-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_item_details_on_hover_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{
        AppraisalSpellView, AppraisalView, DropTarget, MagicInfoView,
    };
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::{ExaminePane, Examined, Item};
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let me = ObjectId(0x5000_0001);
    let (new, old) = (ObjectId(0x8000_0020), ObjectId(0x8000_0021));
    let helm = |id, name: &str, worn| Item {
        id,
        name: name.into(),
        stack: Some(1),
        worn,
        equip_locations: 0x1,
        ..Item::default()
    };
    let spell = |name: &str, description: &str| AppraisalSpellView {
        resolved: true,
        name: name.into(),
        description: description.into(),
        ..AppraisalSpellView::default()
    };
    let view = |level: i32, value: i32, workmanship: i32, success: bool| AppraisalView {
        success,
        delivery: 1,
        value: Some(value),
        burden: Some(250),
        valid_locations: 0x1,
        armor_level: Some(level),
        armor_mods: Some([1.0, 0.8, 1.2, 0.6, 0.4, 0.6, 0.0, 0.4]),
        workmanship: Some(workmanship),
        magic: MagicInfoView {
            spells: Some(vec![
                spell(
                    "Impenetrability II",
                    "Improves a shield or piece of armor's armor value by 50 points.",
                ),
                spell(
                    "Strength Self III",
                    "Increases the wielder's Strength by 20 points.",
                ),
            ]),
            spellcraft: Some(150),
            cur_mana: Some(410),
            max_mana: Some(500),
            mana_rate: Some(-0.05),
            ..MagicInfoView::default()
        },
        ..AppraisalView::default()
    };
    let appraised = |id, title: &str, v: &AppraisalView| {
        let detail = Examined {
            id,
            pane: ExaminePane::Item,
            title: title.into(),
            runs: pyreal_presentation::appraisal::item_description_runs(v)
                .into_iter()
                .map(|r| (r.text, r.same_line, r.color))
                .collect(),
            ..Examined::default()
        };
        Appraised::of(id, v, detail)
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(me),
        pack: vec![helm(new, "Steel Helm", 0)],
        equipped: vec![helm(old, "Leather Cap", 0x1)],
        ..GameState::default()
    };
    state.appraised = vec![
        appraised(new, "Steel Helm", &view(120, 1200, 7, true)),
        appraised(old, "Leather Cap", &view(80, 400, 4, true)),
    ];
    // The cap with Impenetrability VI cast on it.
    let mut buffed = view(280, 400, 4, true);
    if let Some(spells) = buffed.magic.spells.as_mut() {
        spells.push(AppraisalSpellView {
            raw_id: 0x8000_05CE,
            enchantment: true,
            category: 160,
            ..spell(
                "Impenetrability VI",
                "Improves a shield or piece of armor's armor value by 200 points.",
            )
        });
    }
    buffed.enchantment_mods.insert(0x1C, true);
    let coat_places = 0x1E00;
    let piece = |id: u32, name: &str, places: u32| Item {
        equip_locations: places,
        ..helm(ObjectId(id), name, places)
    };
    let armour = |places: u32, level: i32, value: i32| AppraisalView {
        valid_locations: places,
        ..view(level, value, 6, true)
    };
    let mut coat = state.clone();
    coat.pack = vec![piece(0x8000_0030, "Chainmail Coat", 0)];
    coat.pack[0].equip_locations = coat_places;
    coat.equipped = vec![
        piece(0x8000_0031, "Breastplate", 0x200),
        piece(0x8000_0032, "Girth", 0x400),
        piece(0x8000_0033, "Sleeves", 0x1800),
    ];
    coat.appraised = vec![
        appraised(
            ObjectId(0x8000_0030),
            "Chainmail Coat",
            &armour(coat_places, 300, 3000),
        ),
        appraised(
            ObjectId(0x8000_0031),
            "Breastplate",
            &armour(0x200, 350, 1500),
        ),
        appraised(ObjectId(0x8000_0032), "Girth", &armour(0x400, 250, 800)),
        appraised(ObjectId(0x8000_0033), "Sleeves", &armour(0x1800, 200, 900)),
    ];
    for (name, shift, worn) in [
        ("item-details.png", false, None),
        ("item-details-compare.png", true, None),
        (
            "item-details-compare-failed.png",
            true,
            Some(view(80, 400, 4, false)),
        ),
        (
            "item-details-compare-buffed.png",
            true,
            Some(buffed.clone()),
        ),
        ("item-details-compare-coat.png", true, None),
    ] {
        let mut state = if name.ends_with("coat.png") {
            coat.clone()
        } else {
            state.clone()
        };
        if let Some(v) = worn {
            state.appraised[1] = appraised(old, "Leather Cap", &v);
        }
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &state);
        let at =
            h.ui.drops
                .iter()
                .rev()
                .find(|(_, t)| {
                    matches!(
                        t,
                        Some(Drop::Target(DropTarget::ItemListSlot { index: 0, .. }))
                    )
                })
                .map(|(r, _)| *r)
                .expect("the first slot");
        h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
        h.input.shift = shift;
        settle(&mut h, &state);
        write(&dir.join(name), &h, &art);
    }
}

/// Not a claim: who takes an item for a reward, at the end of its details on hover and in the
/// examine window, into `<PYREAL_UI_SHOTS>/turn-in-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_who_takes_an_item_for_a_person_to_look_at() {
    use pyreal_client_contract::view::DropTarget;
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::{ExaminePane, Examined, Item};
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::{EraId, ObjectId};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let id = ObjectId(0x8000_0020);
    for (shot, era_id, wcid, name) in [
        ("1999-many", EraId::Launch, 3669, "Drudge Charm"),
        ("2005-many", EraId::Infiltration, 3669, "Drudge Charm"),
        ("eor-one", EraId::Eor, 24935, "Brood Queen Elder Metathorax"),
        ("eor-two", EraId::Eor, 30201, "Pearl of Defending"),
        ("eor-none", EraId::Eor, 0, "Steel Helm"),
        ("1999-crafting", EraId::Launch, 4763, "Honey"),
        ("eor-crafting", EraId::Eor, 29204, "Tusker Spit"),
        ("eor-both", EraId::Eor, 45876, "Scarlet Red Letter"),
        ("eor-longest", EraId::Eor, 4751, "Mortar and Pestle"),
    ] {
        let item = Item {
            id,
            name: name.into(),
            stack: Some(1),
            wcid,
            ..Item::default()
        };
        let detail = Examined {
            id,
            pane: ExaminePane::Item,
            title: name.into(),
            look: Some(item.clone()),
            runs: vec![
                ("Value: 100".into(), false, 0),
                ("Burden: 50".into(), true, 0),
                ("A trophy taken from a fallen creature.".into(), false, 0),
            ],
            ..Examined::default()
        };
        let mut state = GameState {
            in_world: true,
            name: "Tester".into(),
            era_id,
            player_id: Some(ObjectId(0x5000_0001)),
            pack: vec![item],
            appraised: vec![Appraised {
                id,
                delivery: 1,
                success: true,
                detail: detail.clone(),
                ..Appraised::default()
            }],
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &state);
        let at =
            h.ui.drops
                .iter()
                .rev()
                .find(|(_, t)| {
                    matches!(
                        t,
                        Some(Drop::Target(DropTarget::ItemListSlot { index: 0, .. }))
                    )
                })
                .map(|(r, _)| *r)
                .expect("the first slot");
        h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
        // The era's list is read on a thread of its own.
        std::thread::sleep(std::time::Duration::from_millis(100));
        settle(&mut h, &state);
        write(&dir.join(format!("turn-in-{shot}.png")), &h, &art);
        h.ui.windows.close(WindowId::Inventory);
        h.move_to(0.0, 0.0);
        state.examined = Some(detail);
        state.examine_opened = true;
        h.frame(&state);
        state.examine_opened = false;
        settle(&mut h, &state);
        // With the pointer on the last of the names, which is a link.
        if let Some((r, _)) = h.ui.windows.taker_links.last().cloned() {
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            settle(&mut h, &state);
        }
        write(&dir.join(format!("turn-in-{shot}-examine.png")), &h, &art);
    }
}

/// Not a claim: a spell scroll's details on hover and in the examine window, with its spell known,
/// not known, and of an untrained school, into `<PYREAL_UI_SHOTS>/scroll-{known,unknown,untrained}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_scroll_s_known_spell_line_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{
        AppraisalSpellView, AppraisalView, DropTarget, MagicInfoView,
    };
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::{ExaminePane, Examined, Item};
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let me = ObjectId(0x5000_0001);
    let id = ObjectId(0x8000_0040);
    let title = "Scroll of Revitalize Other I";
    for (name, known, untrained) in [
        ("scroll-known.png", true, None),
        ("scroll-unknown.png", false, None),
        ("scroll-untrained.png", false, Some(2)),
    ] {
        let v = AppraisalView {
            success: true,
            delivery: 1,
            obj_type: pyreal_rules::weenie::item_type::WRITABLE,
            value: Some(50),
            burden: Some(30),
            use_text: Some("Use this item to attempt to learn its spell.".into()),
            magic: MagicInfoView {
                spells: Some(vec![AppraisalSpellView {
                    resolved: true,
                    raw_id: 1183,
                    name: "Revitalize Other I".into(),
                    description: "Restores some of the target's stamina.".into(),
                    ..AppraisalSpellView::default()
                }]),
                ..MagicInfoView::default()
            },
            spell_known: Some(known),
            spell_untrained_school: untrained,
            ..AppraisalView::default()
        };
        let detail = Examined {
            id,
            pane: ExaminePane::Item,
            title: title.into(),
            runs: pyreal_presentation::appraisal::item_description_runs(&v)
                .into_iter()
                .map(|r| (r.text, r.same_line, r.color))
                .collect(),
            notes: pyreal_presentation::appraisal::scroll_spell_line(&v)
                .map(|t| (t.to_owned(), if known { 2 } else { 0 }))
                .into_iter()
                .chain(untrained.map(|s| (pyreal_presentation::spell::untrained_school_line(s), 2)))
                .collect(),
            ..Examined::default()
        };
        let mut state = GameState {
            in_world: true,
            name: "Tester".into(),
            player_id: Some(me),
            pack: vec![Item {
                id,
                name: title.into(),
                stack: Some(1),
                ..Item::default()
            }],
            examine_opened: true,
            examined: Some(detail.clone()),
            ..GameState::default()
        };
        state.appraised = vec![Appraised::of(id, &v, detail)];
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, 0.0);
        h.frame(&state);
        state.examine_opened = false;
        // The examine window to the left, clear of the pack and its tooltip.
        let mut examine = h.ui.windows.state(WindowId::Examine);
        examine.pos = Some((260.0, 160.0));
        h.ui.windows.set_state(WindowId::Examine, examine);
        settle(&mut h, &state);
        let at =
            h.ui.drops
                .iter()
                .rev()
                .find(|(_, t)| {
                    matches!(
                        t,
                        Some(Drop::Target(DropTarget::ItemListSlot { index: 0, .. }))
                    )
                })
                .map(|(r, _)| *r)
                .expect("the first slot");
        h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
        settle(&mut h, &state);
        write(&dir.join(name), &h, &art);
    }
}

/// Not a claim: the inventory searched, with Keep and Junk marks, the question before a Keep item
/// is dropped, and the vendor's Sell tab with Add Junk, into `<PYREAL_UI_SHOTS>/marks-*.png`.
/// With `PYREAL_MAP_DATS` the items carry icons from the data files.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_pack_search_and_item_marks_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ShopView, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::panels::marks::Mark;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = env("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = if dats.join("portal.dat").exists() {
            pyreal_dat::RetailDatStore::open_classic_dir(&dats)
        } else {
            pyreal_dat::RetailDatStore::open_dir(&dats)
        }
        .expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let things = [
        ("Ivory Long Sword", t::MELEE_WEAPON, 0x0600_1355),
        ("Bronze Helm", t::ARMOR, 0x0600_1393),
        ("Salvaged Iron", t::TINKERING_MATERIAL, 0x0600_33A4),
        ("Black Opal", t::GEM, 0x0600_10E6),
        ("Leather Boots", t::ARMOR, 0x0600_1043),
        ("Healing Kit", t::MISC, 0x0600_1062),
        ("Yew Longbow", t::MISSILE_WEAPON, 0x0600_1036),
        ("Chainmail Gauntlets", t::ARMOR, 0x0600_1031),
        ("Bread", t::FOOD, 0x0600_1052),
        ("Copper Ring", t::JEWELRY, 0x0600_10B2),
    ];
    let item = |i: u32, (name, kind, icon): (&str, u32, u32)| Item {
        id: ObjectId(0x8000_0400 + i),
        name: name.into(),
        wcid: 0x400 + i,
        ac_icon: Some(icon),
        stack: Some(1),
        safety: pyreal_client_contract::view::SellSafety {
            appraised: true,
            value: Some(100),
            ..Default::default()
        },
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: (0u32..).zip(things).map(|(i, x)| item(i, x)).collect(),
        pack_capacity: Some(102),
        side_packs: vec![
            (
                item(20, ("Sack", t::CONTAINER, 0x0600_1080)),
                vec![item(21, ("Diamond Helm", t::ARMOR, 0x0600_1393))],
            ),
            (item(22, ("Pouch", t::CONTAINER, 0x0600_1080)), Vec::new()),
        ],
        ..GameState::default()
    };
    // A marked stack shows its count and a marked bag its gauge, clear of the mark.
    state.pack[8].stack = Some(12);
    if let Some(d) = state.pack[2].decoration.as_mut() {
        d.structure = 60;
        d.max_structure = 100;
    }
    let harness = || Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let window = |h: &Harness, id: WindowId| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map(|(_, r)| r)
    };
    let mark = |h: &mut Harness, state: &GameState| {
        let it = pyreal_horizon::ui::panels::marks::carried(state)
            .find(|i| i.id == ObjectId(0x8000_0400))
            .cloned()
            .expect("carried");
        h.ui.windows.marks.set(&it, Some(Mark::Keep));
        let it = pyreal_horizon::ui::panels::marks::carried(state)
            .find(|i| i.id == ObjectId(0x8000_0402))
            .cloned()
            .expect("carried");
        h.ui.windows.marks.set(&it, Some(Mark::Junk));
        let it = pyreal_horizon::ui::panels::marks::carried(state)
            .find(|i| i.id == ObjectId(0x8000_0408))
            .cloned()
            .expect("carried");
        h.ui.windows.marks.set(&it, Some(Mark::Junk));
    };
    let mut h = harness();
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, &state);
    let r = window(&h, WindowId::Inventory);
    write_part(&dir.join("marks-inventory-before.png"), &h, &art, r);
    mark(&mut h, &state);
    settle(&mut h, &state);
    write_part(&dir.join("marks-inventory-marked.png"), &h, &art, r);
    // The Keep and Junk buttons beside Filter, the marked sword selected and the pointer on Keep;
    // then the group bar's.
    {
        let selected = GameState {
            target: Some(pyreal_horizon::ui::game::Target {
                id: ObjectId(0x8000_0400),
                name: "Ivory Long Sword".into(),
                ..Default::default()
            }),
            ..state.clone()
        };
        settle(&mut h, &selected);
        let squares = |h: &Harness| {
            let mut v: Vec<pyreal_horizon::draw::Rect> = h
                .input
                .nav
                .last
                .targets
                .iter()
                .map(|t| t.rect)
                .filter(|r| (r.w - 34.0).abs() < 0.5)
                .collect();
            v.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
            v
        };
        // Tidy, then Keep.
        if let Some(keep) = squares(&h).get(1).copied() {
            h.move_to(keep.x + keep.w / 2.0, keep.y + keep.h / 2.0);
        }
        settle(&mut h, &selected);
        write_part(&dir.join("marks-buttons.png"), &h, &art, r);
        h.move_to(0.0, 0.0);
        h.ui.windows.picked = vec![
            ObjectId(0x8000_0403),
            ObjectId(0x8000_0404),
            ObjectId(0x8000_0405),
        ];
        settle(&mut h, &selected);
        if let Some(junk) = squares(&h).last().copied() {
            h.move_to(junk.x + junk.w / 2.0, junk.y + junk.h / 2.0);
        }
        settle(&mut h, &selected);
        write_part(&dir.join("marks-group-bar.png"), &h, &art, r);
        h.move_to(0.0, 0.0);
        h.ui.windows.picked.clear();
        settle(&mut h, &state);
    }
    h.ui.windows.pack_search = "helm".into();
    settle(&mut h, &state);
    write_part(&dir.join("marks-inventory-search-helm.png"), &h, &art, r);
    h.ui.windows.pack_search = "junk".into();
    settle(&mut h, &state);
    write_part(&dir.join("marks-inventory-search-junk.png"), &h, &art, r);
    h.ui.windows.pack_search.clear();
    // The filter by attributes: a rule on armor, its panel open.
    {
        use pyreal_horizon::ui::panels::pack_filter::{Attr, Rule, Test};
        h.ui.windows.pack_filter.rules = vec![Rule {
            attr: Attr::Kind,
            test: Test::Is,
            value: "armor".into(),
        }];
        show_filter(&mut h, true);
        settle(&mut h, &state);
        let wide = r.map(|r| pyreal_horizon::draw::Rect::new(r.x - 460.0, r.y, r.w + 920.0, r.h));
        write_part(&dir.join("filter-armor.png"), &h, &art, wide);
        h.ui.windows.pack_filter.rules = vec![Rule {
            attr: Attr::Mark,
            test: Test::Is,
            value: "keep".into(),
        }];
        settle(&mut h, &state);
        write_part(&dir.join("filter-mark.png"), &h, &art, wide);
        h.ui.windows.pack_filter.rules.clear();
        show_filter(&mut h, false);
    }
    // The item menu of an unmarked item: its Mark rows show the marks.
    {
        let tile =
            h.ui.drops
                .iter()
                .find(|(_, t)| {
                    matches!(
                        t,
                        Some(pyreal_horizon::ui::kit::Drop::Target(
                            pyreal_client_contract::view::DropTarget::ItemListSlot { index: 1, .. }
                        ))
                    )
                })
                .map(|(r, _)| *r)
                .expect("the helm's slot");
        h.ui.windows.item_menu = Some(pyreal_horizon::ui::panels::pad_items::ItemMenu {
            item: state.pack[1].clone(),
            at: tile,
            world: false,
            window: Some(WindowId::Inventory),
        });
        // Its keys as Horizon binds them.
        let row = |action: u32, key: &str| pyreal_horizon::ui::game::KeyRow {
            map: 0,
            action,
            group: 3,
            caption: String::new(),
            keys: vec![key.into()],
            changed: false,
        };
        let keyed = GameState {
            key_bindings: Some(pyreal_horizon::ui::game::KeyBindingsView {
                rows: vec![
                    row(0x1000_0025, "F"),
                    row(0x1000_002B, "G"),
                    row(
                        pyreal_client_contract::actions::pyreal::MARK_KEEP.0,
                        "Ctrl+K",
                    ),
                    row(
                        pyreal_client_contract::actions::pyreal::MARK_JUNK.0,
                        "Ctrl+J",
                    ),
                ],
                capture: None,
                refused: None,
            }),
            ..state.clone()
        };
        settle(&mut h, &keyed);
        let tall = r.map(|r| pyreal_horizon::draw::Rect::new(r.x, r.y, r.w, r.h + 260.0));
        write_part(&dir.join("marks-item-menu.png"), &h, &art, tall);
        h.ui.windows.item_menu = None;
    }
    let mut drop = vec![pyreal_client_contract::UiRequest::PutInWorld(ObjectId(
        0x8000_0400,
    ))];
    h.ui.windows.hold_keep(&state, (0.0, 0.0), &mut drop);
    settle(&mut h, &state);
    write(&dir.join("marks-keep-question.png"), &h, &art);
    // A piece of an equipment set put on the sell list, and one marked Keep too.
    {
        use pyreal_horizon::ui::panels::equipment_sets::{Choice, EquipmentSet, SetSlot};
        h.ui.windows.keep_asked.clear();
        for (n, id) in [0x8000_0401, 0x8000_0400]
            .into_iter()
            .map(ObjectId)
            .enumerate()
        {
            let it = pyreal_horizon::ui::panels::marks::carried(&state)
                .find(|i| i.id == id)
                .cloned()
                .expect("carried");
            h.ui.windows.equipment_sets.sets = vec![EquipmentSet {
                id: 1,
                name: "Tank".into(),
                slots: vec![SetSlot {
                    location: pyreal_rules::slots::loc::MELEE_WEAPON,
                    choice: Choice::Wear,
                    item: Some(id),
                    name: it.name,
                }],
            }];
            let mut sell = vec![pyreal_client_contract::UiRequest::VendorAddToSell { item: id }];
            h.ui.windows.hold_keep(&state, (0.0, 0.0), &mut sell);
            settle(&mut h, &state);
            write(
                &dir.join(["marks-set-question.png", "marks-keep-set-question.png"][n]),
                &h,
                &art,
            );
            h.ui.windows.keep_asked.clear();
        }
    }

    state.shop = Some(ShopView {
        open: true,
        sell_mode: true,
        ..ShopView::default()
    });
    let mut h = harness();
    h.frame(&state);
    mark(&mut h, &state);
    settle(&mut h, &state);
    let r = window(&h, WindowId::Vendor);
    write_part(&dir.join("marks-vendor-sell.png"), &h, &art, r);
}

/// Not a claim: floating combat numbers over a creature and over the character a moment into a
/// fight, into `<PYREAL_UI_SHOTS>/combat-numbers-<ms>.png` for each age in `PYREAL_UI_AGES`
/// (milliseconds, default `150,500,1000`). The creature's head stands at `PYREAL_UI_OVER` (`x,y`,
/// default `957,486`) and the character's at `PYREAL_UI_PLAYER` (default `960,900`).
/// `PYREAL_UI_BACKDROP` puts a picture of the world under them.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_combat_numbers_for_a_person_to_look_at() {
    use pyreal_client_model::chat::text_type;
    use pyreal_horizon::draw::{Rect, Spot};
    use pyreal_horizon::ui::game::{BlipKind, ChatLine, Nameplate, Relation, Target};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let point = |name: &str, default: (f32, f32)| {
        std::env::var(name).ok().map_or(default, |v| {
            let (x, y) = v.split_once(',').expect("x,y");
            (x.parse().expect("x"), y.parse().expect("y"))
        })
    };
    let over = point("PYREAL_UI_OVER", (957.0, 486.0));
    let player_at = point("PYREAL_UI_PLAYER", (960.0, 900.0));
    let (player, flamma) = (ObjectId(0x5000_0001), ObjectId(0x8300_0801));
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        player_id: Some(player),
        radar_range: 75.0,
        target: Some(Target {
            id: flamma,
            name: "Flamma".into(),
            relation: Relation::Engaged,
            ..Target::default()
        }),
        nameplates: vec![Nameplate {
            id: flamma,
            name: "Flamma".into(),
            x: over.0,
            y: over.1,
            kind: BlipKind::Selected,
            selected: true,
            bounds: Rect::new(over.0 - 40.0, over.1, 80.0, 200.0),
            distance: Some(12.0),
            nearness: 1.0,
        }],
        ..GameState::default()
    };
    let lines = [
        (
            text_type::COMBAT_SELF,
            "You slash Flamma for 38 points of slashing damage!",
        ),
        (
            text_type::MAGIC,
            "You freeze Flamma for 112 points with Frost Bolt VI.",
        ),
        (text_type::COMBAT_SELF, "Flamma evaded your attack."),
        (
            text_type::MAGIC,
            "Critical hit! You freeze Flamma for 246 points with Frost Bolt VI.",
        ),
        (
            text_type::COMBAT_ENEMY,
            "Flamma burns your chest for 27 points of fire damage!",
        ),
        (
            text_type::MAGIC,
            "You cast Heal Self VI and restore 80 points of your health.",
        ),
    ];
    let ages: Vec<u32> = std::env::var("PYREAL_UI_AGES")
        .unwrap_or_else(|_| "150,500,1000".into())
        .split(',')
        .map(|a| a.trim().parse().expect("milliseconds"))
        .collect();
    for age in ages {
        let mut h = Harness::with_built_in_art();
        // A line every tenth of a second, the last `age` ago.
        for (ty, text) in lines {
            state.new_chat = vec![ChatLine {
                chat_type: u8::try_from(ty).expect("a chat type"),
                text: text.into(),
                window: 0,
            }];
            h.frame(&state);
            state.new_chat.clear();
            for _ in 0..5 {
                h.frame(&state);
            }
        }
        for _ in 0..(age * 60 / 1000) {
            h.frame(&state);
        }
        h.list.follow(|id, _| {
            let (x, y) = if id == player { player_at } else { over };
            Some(Spot::at(x, y))
        });
        let art = Arc::clone(&h.ui.art);
        write(&dir.join(format!("combat-numbers-{age}.png")), &h, &art);
    }
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_death_recap_for_a_person_to_look_at() {
    use pyreal_client_model::chat::text_type;
    use pyreal_horizon::ui::game::{ChatLine, Vital};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let world = |deaths| GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        here: Some((40.4, 34.5)),
        health: Vital {
            current: 100,
            max: 100,
        },
        deaths: Some(deaths),
        wall: 1_798_000_000,
        ..GameState::default()
    };
    // Each picture's name, then its lines: chat type, text and the health after it.
    type Lines = &'static [(u32, &'static str, u32)];
    let fights: [(&str, Lines); 3] = [
        (
            "death-recap",
            &[
                (
                    text_type::COMBAT_ENEMY,
                    "Mosswart Elder slashes your chest for 24 points of slashing damage!",
                    76,
                ),
                (
                    text_type::MAGIC,
                    "Mosswart Elder scorches you for 41 points with Flame Bolt IV.",
                    35,
                ),
                (
                    text_type::MAGIC,
                    "You cast Heal Self VI and restore 52 points of your health.",
                    87,
                ),
                (
                    text_type::MAGIC,
                    "Drudge Sorcerer casts Drain Health and drains 18 points of your health.",
                    69,
                ),
                (
                    text_type::COMBAT_ENEMY,
                    "Mosswart Elder cuts your hand for 15 points of slashing damage!",
                    54,
                ),
                (
                    text_type::MAGIC,
                    "You receive 9 points of periodic nether damage.",
                    45,
                ),
                (
                    text_type::DEFAULT,
                    "Mosswart Elder cleaves you in twain!",
                    0,
                ),
            ],
        ),
        (
            "death-recap-no-hits",
            &[(text_type::DEFAULT, "You died!", 0)],
        ),
        // DreamWeave's death line, which ends with the killing blow's numbers.
        (
            "death-recap-told",
            &[
                (
                    text_type::COMBAT_ENEMY,
                    "Mosswart Elder slashes your chest for 42 points of slashing damage!",
                    58,
                ),
                (
                    text_type::DEFAULT,
                    "Mosswart Elder cleaves you in twain! \
                     (Killing blow: 1551 damage. You had 58/100 health.)",
                    0,
                ),
            ],
        ),
    ];
    for (name, lines) in fights {
        let mut h = Harness::with_built_in_art();
        h.ui.options.death_recap_opens = true;
        let mut state = world(3);
        settle(&mut h, &state);
        // An earlier death, a few minutes before, for the list of deaths.
        if name == "death-recap" {
            state.new_chat = vec![ChatLine {
                chat_type: u8::try_from(text_type::DEFAULT).expect("a chat type"),
                text: "Drudge Skulker splits you apart!".into(),
                window: 0,
            }];
            state.deaths = Some(4);
            h.frame(&state);
            state.new_chat.clear();
            for _ in 0..60 * 150 {
                h.frame(&state);
            }
            state.wall += 150;
        }
        let died = state.deaths.unwrap_or(3) + 1;
        for (i, (ty, text, health)) in lines.iter().enumerate() {
            state.health.current = *health;
            if i + 1 == lines.len() {
                state.deaths = Some(died);
            }
            state.new_chat = vec![ChatLine {
                chat_type: u8::try_from(*ty).expect("a chat type"),
                text: (*text).into(),
                window: 0,
            }];
            h.frame(&state);
            state.new_chat.clear();
            for _ in 0..40 {
                h.frame(&state);
            }
        }
        // The items lost, a few seconds after the death, and the vitae penalty.
        if name == "death-recap" {
            state.new_chat = vec![ChatLine {
                chat_type: 0,
                text: "You've lost 312 Pyreals, your 4 Mana Charges, and your Iron Kite Shield!"
                    .into(),
                window: 0,
            }];
            h.frame(&state);
            state.new_chat.clear();
            state.vitae = Some(0.95);
        }
        state.here = Some((40.4, 33.0));
        state.health.current = 100;
        settle(&mut h, &state);
        let art = Arc::clone(&h.ui.art);
        let k = h.ui.layout_scale(h.screen);
        let window =
            h.ui.windows
                .rects(k)
                .into_iter()
                .find(|(id, _)| *id == WindowId::Journal)
                .map(|(_, r)| r.inset(-12.0));
        write_part(&dir.join(format!("{name}.png")), &h, &art, window);
        write(&dir.join(format!("{name}-screen.png")), &h, &art);
    }

    // Deaths of other days, read from the file, with what became of the corpse of two of them:
    // the chosen one's recap, and the question Clear All asks.
    use pyreal_horizon::ui::death_recap::{Asked, CorpseState, Recap};
    let mut h = Harness::with_built_in_art();
    let mut state = world(9);
    settle(&mut h, &state);
    let days = [
        (400, "Olthoi Soldier", None),
        (31, "Tusker Guard", Some(CorpseState::Opened)),
        (2, "Mosswart Elder", Some(CorpseState::Gone)),
        (0, "Drudge Skulker", Some(CorpseState::Opened)),
    ];
    for (n, (ago, killer, corpse)) in (1..).zip(days) {
        let recap = Recap {
            number: n,
            wall: state.wall - ago * 86_400 - 5_400,
            named: Some(killer.into()),
            line: Some(format!("{killer} cleaves you in twain!")),
            health: (0_u8..61).map(|i| 1.0 - f32::from(i) / 60.0).collect(),
            loss: Some(pyreal_horizon::ui::death_recap::Loss {
                items: vec!["312 Pyreals".into(), "Iron Kite Shield".into()],
                ..Default::default()
            }),
            corpse,
            ..Recap::default()
        };
        if let Some(before) = h.ui.windows.death_recap.last.replace(recap) {
            h.ui.windows.death_recap.earlier.push_front(before);
        }
    }
    state.vitae = Some(0.95);
    h.ui.windows.show_deaths(0.0);
    settle(&mut h, &state);
    let art = Arc::clone(&h.ui.art);
    let k = h.ui.layout_scale(h.screen);
    let rects = h.ui.windows.rects(k);
    let journal = rects.into_iter().find(|(id, _)| *id == WindowId::Journal);
    let window = journal.map(|(_, r)| r.inset(-12.0));
    write_part(&dir.join("deaths-kept.png"), &h, &art, window);
    h.ui.windows.death_recap.asked = Some(Asked::All);
    settle(&mut h, &state);
    write(&dir.join("deaths-kept-clear-all.png"), &h, &art);
}

/// Not a claim: Item Counts on the HUD with four items, one of them none left, into
/// `<PYREAL_UI_SHOTS>/item-counts.png`. `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_item_counts_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |name: &str, icon: u32, obj_type: u32, stack: u32| Item {
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            obj_type,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let carried = vec![
        item("Healing Kit", 0x0600_2209, 0x80, 1),
        item("Health Potion", 0x0600_32D5, 0x20, 5),
        item("Prismatic Taper", 0x0600_1056, 0x1000, 80),
    ];
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        pack: carried.clone(),
        item_counts: vec![
            ("Healing Kit".into(), 1),
            ("Health Potion".into(), 5),
            ("Mana Potion".into(), 0),
            ("Prismatic Taper".into(), 80),
        ],
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.options.item_counts = true;
    // The list is read for the character on its first frame in the world.
    h.frame(&state);
    for it in carried.iter().take(2) {
        h.ui.windows.item_counts.add(it);
    }
    h.ui.windows
        .item_counts
        .add(&item("Mana Potion", 0x0600_32E1, 0x20, 1));
    h.ui.windows.item_counts.add(&carried[2]);
    settle(&mut h, &state);
    write_part(
        &dir.join("item-counts.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(1380.0, 0.0, 540.0, 520.0)),
    );
}

/// Not a claim: the shortcut bar with two healing kits, two stacks and a single sword on it, a
/// kit's uses before and after one is spent, into `<PYREAL_UI_SHOTS>/quickbar-uses.png` and
/// `quickbar-uses-after.png`, and the same items in the pack, `quickbar-uses-pack.png`.
/// `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_shortcut_bar_s_uses_and_stacks_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::{Item, Shortcut};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |n: u32, name: &str, icon: u32, obj_type: u32, stack: u32, uses: (u32, u32)| Item {
        id: ObjectId(0x8000_0500 + n),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            obj_type,
            icon_id: icon,
            stack_size: stack,
            structure: uses.0,
            max_structure: uses.1,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let bar = |kit_uses: u32| {
        [
            item(0, "Healing Kit", 0x0600_2209, 0x80, 1, (kit_uses, 25)),
            item(1, "Healing Kit", 0x0600_2209, 0x80, 1, (9, 25)),
            item(2, "Health Potion", 0x0600_32D5, 0x20, 5, (0, 0)),
            item(3, "Prismatic Taper", 0x0600_1056, 0x1000, 80, (0, 0)),
            item(4, "Ivory Long Sword", 0x0600_1355, 0x1, 1, (0, 0)),
        ]
        .into_iter()
        .zip(0u32..)
        .map(|(it, index)| Shortcut {
            index,
            name: it.name.clone(),
            object: Some(it.id),
            spell: None,
            ac_icon: it.ac_icon,
            cooldown: None,
            look: Some(it),
        })
        .collect::<Vec<_>>()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let part = Some(pyreal_horizon::draw::Rect::new(560.0, 960.0, 800.0, 80.0));
    for (uses, name) in [(25, "quickbar-uses.png"), (24, "quickbar-uses-after.png")] {
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            shortcuts: bar(uses),
            pack: bar(uses).into_iter().filter_map(|s| s.look).collect(),
            ..GameState::default()
        };
        settle(&mut h, &state);
        // The second kit marked Keep once the character's marks are read, beside its gauge.
        if let Some(it) = bar(uses)[1].look.as_ref() {
            h.ui.windows
                .marks
                .set(it, Some(pyreal_horizon::ui::panels::marks::Mark::Keep));
        }
        settle(&mut h, &state);
        write_part(&dir.join(name), &h, &art, part);
    }
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        shortcuts: bar(24),
        pack: bar(24).into_iter().filter_map(|s| s.look).collect(),
        ..GameState::default()
    };
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, &state);
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r);
    write_part(&dir.join("quickbar-uses-pack.png"), &h, &art, r);
}

/// Show or hide the Filter Items window.
fn show_filter(h: &mut Harness, on: bool) {
    if on {
        h.ui.windows.open(WindowId::FilterItems, 0.0);
    } else {
        h.ui.windows.close(WindowId::FilterItems);
    }
}

/// The inventory with Filter Items open on an armor rule, at each interface scale, in the pad's
/// mode with its focus on Add Rule, and with eight rules, into `<PYREAL_UI_SHOTS>/filter-<scale>.png`,
/// `filter-pad.png` and `filter-eight.png`. `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_filter_items_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::options::HorizonOptions;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::panels::pack_filter::{Attr, Rule, Test};
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |i: u32, name: &str, kind: u32, icon: u32| Item {
        id: ObjectId(0x8000_0400 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: vec![
            item(0, "Long Sword", t::MELEE_WEAPON, 0x0600_10DA),
            item(1, "Bronze Helm", t::ARMOR, 0x0600_1393),
            item(2, "Leather Boots", t::ARMOR, 0x0600_1043),
            item(3, "Ruby", t::GEM, 0x0600_2025),
        ],
        pack_capacity: Some(102),
        ..GameState::default()
    };
    let shots: [(&str, f32, (f32, f32), bool); 6] = [
        ("filter-1.0", 1.0, (1920.0, 1080.0), false),
        ("filter-1.25", 1.25, (1920.0, 1080.0), false),
        ("filter-1.5", 1.5, (2560.0, 1440.0), false),
        ("filter-2.0", 2.0, (3840.0, 2160.0), false),
        ("filter-pad", 1.0, (1920.0, 1080.0), true),
        ("filter-eight", 1.0, (1920.0, 1080.0), false),
    ];
    for (name, scale, screen, pad) in shots {
        let options = HorizonOptions {
            scale: Some(scale),
            ..HorizonOptions::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), options),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen,
        };
        h.move_to(-50.0, -50.0);
        h.ui.windows.open(WindowId::Inventory, 0.0);
        h.frame(&state);
        h.ui.windows.pack_filter.rules = vec![
            Rule {
                attr: Attr::Kind,
                test: Test::Is,
                value: "armor".into(),
            },
            Rule::new(Attr::Imbued),
        ];
        if name == "filter-eight" {
            let kinds = [Attr::Imbued, Attr::Tinkered, Attr::Attuned, Attr::Rare];
            for a in kinds.iter().chain(&kinds).take(6) {
                h.ui.windows.pack_filter.rules.push(Rule::new(*a));
            }
        }
        show_filter(&mut h, true);
        settle(&mut h, &state);
        if pad {
            // The pad's focus on Add Rule, the 110-wide button with the most room above it.
            h.input.pad.mode = Some(pyreal_horizon::ui::input::PadHints::Cursor);
            let add = h
                .input
                .nav
                .last
                .targets
                .iter()
                .map(|t| t.rect)
                .filter(|r| (r.w - 110.0).abs() < 0.5)
                .min_by(|a, b| a.y.total_cmp(&b.y));
            for _ in 0..30 {
                h.input.pad.focus = add;
                h.frame(&state);
            }
        }
        let r =
            h.ui.windows
                .rects(scale)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Inventory)
                .map(|(_, r)| r)
                .expect("the inventory");
        let k = scale;
        let x = (r.x - 520.0 * k).max(0.0);
        let part = pyreal_horizon::draw::Rect::new(
            x,
            (r.y - 40.0 * k).max(0.0),
            (r.right() + 520.0 * k).min(screen.0) - x,
            r.h + 80.0 * k,
        );
        write_part(&dir.join(format!("{name}.png")), &h, &art, Some(part));
        h.ui.windows.pack_filter.rules.clear();
        show_filter(&mut h, false);
    }
}

/// Not a claim: loot sorting's Sort Into list on a gem, the Sack's mark, a picked group's bar and
/// the Loot Sorting panel, the open Sack's foot and its Rename box, into
/// `<PYREAL_UI_SHOTS>/sort-into.png`, `group-bar.png`, `sort-panel.png`, `sort-files.png`, `sort-pack-foot.png` and
/// `sort-rename.png`. `PYREAL_MAP_DATS` names the
/// data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_loot_sorting_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::panels::sort::{SortBy, SortMenu};
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |i: u32, name: &str, kind: u32, icon: u32, stack: u32| Item {
        id: ObjectId(0x8000_0400 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            items_capacity: if kind == t::CONTAINER { 24 } else { 0 },
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let sack = item(20, "Sack", t::CONTAINER, 0x0600_1080, 1);
    let ruby = item(1, "Ruby", t::GEM, 0x0600_2025, 3);
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: vec![
            item(0, "Long Sword", t::MELEE_WEAPON, 0x0600_10DA, 1),
            ruby.clone(),
            item(2, "Salvaged Iron", t::TINKERING_MATERIAL, 0x0600_2082, 1),
        ],
        pack_capacity: Some(102),
        side_packs: vec![
            (
                sack.clone(),
                vec![item(21, "Emerald", t::GEM, 0x0600_2023, 2)],
            ),
            (item(22, "Pouch", t::CONTAINER, 0x0600_1080, 1), Vec::new()),
            (item(23, "Sack", t::CONTAINER, 0x0600_1080, 1), Vec::new()),
        ],
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Inventory, 0.0);
    h.frame(&state);
    h.ui.windows
        .sort_rules
        .set(sack.id, SortBy::Kind(t::TINKERING_MATERIAL));
    h.ui.windows
        .sort_rules
        .set(sack.id, SortBy::Name("Prismatic Taper".into()));
    settle(&mut h, &state);
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r)
            .expect("the inventory");
    let tile =
        h.ui.drops
            .iter()
            .find(|(_, t)| {
                matches!(
                    t,
                    Some(pyreal_horizon::ui::kit::Drop::Target(
                        pyreal_client_contract::view::DropTarget::ItemListSlot { index: 1, .. }
                    ))
                )
            })
            .map(|(r, _)| *r)
            .expect("the ruby's slot");
    h.ui.windows.sort_menu = Some(SortMenu {
        item: ruby,
        at: tile,
    });
    settle(&mut h, &state);
    let wide = pyreal_horizon::draw::Rect::new(r.x - 300.0, r.y - 10.0, r.w + 320.0, r.h + 20.0);
    write_part(&dir.join("sort-into.png"), &h, &art, Some(wide));
    h.ui.windows.sort_menu = None;
    // Three items picked as a group: the bar in the splitter's place.
    h.ui.windows.picked = state.pack.iter().map(|i| i.id).collect();
    settle(&mut h, &state);
    write_part(&dir.join("group-bar.png"), &h, &art, Some(wide));
    h.ui.windows.picked.clear();
    // The Loot Sorting panel, the pointer on the Salvage rule.
    {
        use pyreal_horizon::ui::panels::marks::Mark;
        use pyreal_horizon::ui::panels::sort::SortRule;
        h.ui.windows.sort_rules.add(SortRule {
            pack: ObjectId(0x8000_0400 + 23),
            by: SortBy::Kind(t::GEM),
        });
        h.ui.windows.sort_rules.add(SortRule {
            pack: ObjectId(0x8000_0400 + 22),
            by: SortBy::Mark(Mark::Junk),
        });
    }
    h.ui.windows.open(WindowId::LootSorting, 0.0);
    settle(&mut h, &state);
    let sorting =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::LootSorting)
            .map(|(_, r)| r)
            .expect("the Loot Sorting window");
    // The pointer on the first rule.
    h.move_to(sorting.x + 40.0, sorting.y + 110.0);
    settle(&mut h, &state);
    let both = pyreal_horizon::draw::Rect::new(
        sorting.x - 10.0,
        r.y.min(sorting.y) - 10.0,
        r.right() - sorting.x + 20.0,
        r.h.max(sorting.h) + 20.0,
    );
    write_part(&dir.join("sort-panel.png"), &h, &art, Some(both));
    // The result line after an import, beside Import and Export.
    h.ui.windows.exchange.can_browse = true;
    let now = h.ui.time;
    h.ui.windows.exchange.tell(
        pyreal_horizon::ui::panels::file_exchange::Subject::Sort,
        "Imported 3 rules. 1 left out.".to_owned(),
        now,
    );
    settle(&mut h, &state);
    write_part(&dir.join("sort-files.png"), &h, &art, Some(both));
    h.move_to(0.0, 0.0);
    h.ui.windows.close(WindowId::LootSorting);
    // The Sack open: what it takes, at its foot.
    let sack_tile =
        h.ui.drops
            .iter()
            .find(|(_, t)| {
                matches!(
                    t,
                    Some(pyreal_horizon::ui::kit::Drop::Target(
                        pyreal_client_contract::view::DropTarget::Container(id)
                    )) if *id == sack.id
                )
            })
            .map(|(r, _)| *r)
            .expect("the Sack's tile");
    h.move_to(sack_tile.x + 20.0, sack_tile.y + 20.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("sort-pack-foot.png"), &h, &art, Some(r));
    // Renaming it.
    h.ui.windows.rename_box = Some(pyreal_horizon::ui::panels::pack_names::RenameBox {
        pack: sack.id,
        name: "Gem Sack".into(),
        at: sack_tile,
    });
    settle(&mut h, &state);
    write_part(&dir.join("sort-rename.png"), &h, &art, Some(r));
}

/// Not a claim: the inventory with the main pack and eight side packs, then the pointer on the
/// Loot Sorting button, into `<PYREAL_UI_SHOTS>/packs-all.png` and `packs-sort-tip.png`.
/// `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_inventory_with_every_pack_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |i: u32, name: &str, kind: u32, icon: u32| Item {
        id: ObjectId(0x8000_0600 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            items_capacity: if kind == t::CONTAINER { 24 } else { 0 },
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let kinds = [
        ("Long Sword", t::MELEE_WEAPON, 0x0600_10DA),
        ("Ruby", t::GEM, 0x0600_2025),
        ("Salvaged Iron", t::TINKERING_MATERIAL, 0x0600_2082),
        ("Emerald", t::GEM, 0x0600_2023),
    ];
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: (0..60)
            .map(|n| {
                let (name, kind, icon) = kinds[n as usize % kinds.len()];
                item(n, name, kind, icon)
            })
            .collect(),
        pack_capacity: Some(102),
        burden: Some(0.6),
        side_packs: (0..8)
            .map(|n| (item(100 + n, "Sack", t::CONTAINER, 0x0600_1080), Vec::new()))
            .collect(),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, &state);
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r)
            .expect("the inventory");
    let wide = pyreal_horizon::draw::Rect::new(r.x - 10.0, r.y - 10.0, r.w + 20.0, r.h + 140.0);
    write_part(&dir.join("packs-all.png"), &h, &art, Some(wide));
    // The Loot Sorting button: the lowest of the window's buttons at its left.
    let button = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|b| r.contains(b.x, b.y) && b.x < r.x + 80.0 && b.w < 50.0 && b.h < 40.0)
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .expect("the Loot Sorting button");
    h.move_to(button.x + button.w / 2.0, button.y + button.h / 2.0);
    settle(&mut h, &state);
    write_part(&dir.join("packs-sort-tip.png"), &h, &art, Some(wide));
}

/// Not a claim: the Shop and the Inventory at their own sizes, at their least, wide, tall and
/// large, at two interface scales, as `<PYREAL_UI_SHOTS>/sized-<window>-<shape>-<scale>.png`; at
/// their least, the Shop's Sell tab and the Inventory with things picked too.
/// `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_shop_and_the_inventory_at_their_sizes_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let icons = [0x0600_10DA, 0x0600_2025, 0x0600_2082, 0x0600_2023];
    let names = ["Long Sword", "Ruby", "Salvaged Iron", "Emerald"];
    let mut state = panes::sizes::carrying();
    let decorate = |i: usize, item: &mut pyreal_horizon::ui::game::Item, name: bool| {
        item.ac_icon = Some(icons[i % 4]);
        item.decoration = Some(SlotDecoration {
            icon_id: icons[i % 4],
            ..item.decoration.unwrap_or_default()
        });
        if name {
            item.name = names[i % 4].into();
        }
    };
    state.pack.truncate(61);
    for (i, item) in state.pack.iter_mut().enumerate() {
        decorate(i, item, true);
    }
    for (pack, _) in &mut state.side_packs {
        pack.ac_icon = Some(0x0600_1080);
        pack.decoration = Some(SlotDecoration {
            icon_id: 0x0600_1080,
            items_capacity: 24,
            ..SlotDecoration::default()
        });
    }
    if let Some(shop) = state.shop.as_mut() {
        for (i, r) in shop.stock.iter_mut().enumerate() {
            r.icon = Some(pyreal_primitives::DataId(icons[i % 4]));
            if i % 3 != 0 {
                r.name = names[i % 4].into();
            }
        }
        for (i, r) in shop.buy_list.iter_mut().enumerate() {
            r.icon = Some(pyreal_primitives::DataId(icons[i % 4]));
        }
    }
    for (id, name) in [
        (WindowId::Inventory, "inventory"),
        (WindowId::Vendor, "shop"),
    ] {
        for scale in [1.0, 1.5] {
            let least = panes::sizes::shapes(id)[1].1;
            for (shape, size) in panes::sizes::shapes(id)
                .into_iter()
                .chain([("picked", least)])
            {
                let mut h = Harness {
                    ui: HorizonUi::new(
                        Arc::clone(&art),
                        pyreal_horizon::options::HorizonOptions {
                            scale: Some(scale),
                            ..Default::default()
                        },
                    ),
                    list: DrawList::default(),
                    input: InputFrame::default(),
                    screen: (2880.0, 1620.0),
                };
                let mut state = state.clone();
                state.shop = state.shop.filter(|_| id == WindowId::Vendor);
                if let Some(shop) = state.shop.as_mut().filter(|_| shape == "picked") {
                    shop.sell_mode = true;
                    shop.sell_list = shop.stock[..12].to_vec();
                    for r in &mut shop.sell_list {
                        (r.amount, r.stack_size) = (100, 100);
                    }
                } else if shape == "picked" {
                    h.ui.windows.picked = state.pack[..3].iter().map(|i| i.id).collect();
                }
                h.ui.windows.sizes.give(id, size);
                h.ui.windows.open(id, 0.0);
                settle(&mut h, &state);
                let k = h.ui.layout_scale(h.screen);
                let r =
                    h.ui.windows
                        .rects(k)
                        .into_iter()
                        .find(|(w, _)| *w == id)
                        .map(|(_, r)| r)
                        .expect("open");
                // The pointer on the corner, whose mark is lit.
                h.move_to(r.right() - 6.0, r.bottom() - 6.0);
                // A row of the stock chosen: its name, cost and number.
                if id == WindowId::Vendor {
                    let row =
                        pyreal_horizon::draw::Rect::new(r.x + 60.0 * k, r.y + 110.0 * k, 1.0, 1.0);
                    panes::common::click_rect(&mut h, &state, row);
                    h.move_to(r.right() - 6.0, r.bottom() - 6.0);
                }
                settle(&mut h, &state);
                let file = dir.join(format!("sized-{name}-{shape}-{scale}.png"));
                write_part(&file, &h, &art, Some(r));
            }
        }
    }
}

/// Not a claim: each page of the windows the player sizes at its own size, its least, its widest
/// and tall, at `PYREAL_UI_SCALE` (default 1), into `<PYREAL_UI_SHOTS>/page-<name>-<shape>.png`.
/// `PYREAL_UI_PAGES` names the pages by the start of their names, commas between.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_sized_windows_pages_for_a_person_to_look_at() {
    use panes::sized_pages as sized;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let env = |name: &str| std::env::var(name).ok();
    let scale = env("PYREAL_UI_SCALE").map_or(1.0, |v| v.parse().expect("a scale"));
    let wanted = env("PYREAL_UI_PAGES").unwrap_or_default();
    for page in sized::pages() {
        if !wanted.split(',').any(|w| page.name.starts_with(w)) {
            continue;
        }
        for (shape, size) in sized::shapes(page.id) {
            let mut h = sized::opened(&page, scale, size);
            settle(&mut h, &page.state);
            let r = sized::window(&h, page.id);
            let file = dir.join(format!("page-{}-{shape}.png", page.name));
            write_part(&file, &h, sized::art(), Some(r));
        }
    }
}

/// Not a claim: Reset Layout on the Interface page, and its question with and without windows that
/// pop out, at `PYREAL_UI_SCALE` (default 1), into `<PYREAL_UI_SHOTS>/reset-layout-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_reset_layout_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let scale = std::env::var("PYREAL_UI_SCALE").map_or(1.0, |v| v.parse().expect("a scale"));
    for (name, popouts, asked) in [
        ("page", true, false),
        ("asked", true, true),
        ("asked-no-popouts", false, true),
    ] {
        let (mut h, state) = panes::reset_layout::interface_page(popouts, scale);
        let button = panes::reset_layout::button(&h);
        h.move_to(button.x + 10.0, button.y + 10.0);
        settle(&mut h, &state);
        if asked {
            h.press();
            h.frame(&state);
            h.release();
            settle(&mut h, &state);
        }
        let art = panes::sized_pages::art();
        write_part(&dir.join(format!("reset-layout-{name}.png")), &h, art, None);
    }
}

/// Not a claim: the inventory's pack column with five packs carried of seven places and of eight,
/// and with all of the eight carried, into `<PYREAL_UI_SHOTS>/pack-places-*.png`.
/// `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_inventory_s_free_pack_places_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |i: u32, name: &str, kind: u32, icon: u32| Item {
        id: ObjectId(0x8000_0600 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            items_capacity: if kind == t::CONTAINER { 24 } else { 0 },
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    for (carried, places) in [(5, 7), (5, 8), (7, 7), (7, 8)] {
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            address: "127.0.0.1:9000".into(),
            player_id: Some(ObjectId(0x5000_0001)),
            pack: (0..30)
                .map(|n| item(n, "Ruby", t::GEM, 0x0600_2025))
                .collect(),
            pack_capacity: Some(102),
            side_pack_places: Some(places),
            burden: Some(0.6),
            side_packs: (0..carried)
                .map(|n| (item(100 + n, "Sack", t::CONTAINER, 0x0600_1080), Vec::new()))
                .collect(),
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &state);
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Inventory)
                .map(|(_, r)| r)
                .expect("the inventory");
        let wide = pyreal_horizon::draw::Rect::new(r.x - 10.0, r.y - 10.0, r.w + 20.0, r.h + 20.0);
        let name = format!("pack-places-{carried}-of-{places}.png");
        write_part(&dir.join(name), &h, &art, Some(wide));
    }
}

/// Not a claim: the inventory scrolled to the end of a main pack holding 78 of 102, and open on a
/// side pack holding 5 of 12, 18 and 24, into `<PYREAL_UI_SHOTS>/pack-slots-*.png`.
/// `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_inventory_s_empty_slots_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{DropTarget, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    const SIDE_PACK: ObjectId = ObjectId(0x8000_0700);
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |id: ObjectId, name: &str, kind: u32, icon: u32, capacity: i32| Item {
        id,
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            items_capacity: capacity,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let rubies = |n: u32| -> Vec<Item> {
        (0..n)
            .map(|i| item(ObjectId(0x8000_0600 + i), "Ruby", t::GEM, 0x0600_2025, 0))
            .collect()
    };
    for (file, side) in [
        ("main-102", None),
        ("side-12", Some(12)),
        ("side-18", Some(18)),
        ("side-24", Some(24)),
    ] {
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            address: "127.0.0.1:9000".into(),
            player_id: Some(ObjectId(0x5000_0001)),
            pack: rubies(if side.is_none() { 78 } else { 0 }),
            pack_capacity: Some(102),
            burden: Some(0.6),
            side_packs: vec![(
                item(
                    SIDE_PACK,
                    "Pack",
                    t::CONTAINER,
                    0x0600_1080,
                    side.unwrap_or(24),
                ),
                rubies(if side.is_some() { 5 } else { 0 }),
            )],
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &state);
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Inventory)
                .map(|(_, r)| r)
                .expect("the inventory");
        if side.is_some() {
            let tile =
                h.ui.drops
                    .iter()
                    .find(|(_, t)| {
                        matches!(t, Some(Drop::Target(DropTarget::Container(c))) if *c == SIDE_PACK)
                    })
                    .map(|(r, _)| *r)
                    .expect("the side pack's tile");
            h.move_to(tile.x + tile.w / 2.0, tile.y + tile.h / 2.0);
            h.press();
            h.frame(&state);
            h.release();
            h.frame(&state);
        } else {
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            for _ in 0..20 {
                h.input.wheel = -1.0;
                h.frame(&state);
            }
        }
        h.move_to(-50.0, -50.0);
        settle(&mut h, &state);
        write_part(
            &dir.join(format!("pack-slots-{file}.png")),
            &h,
            &art,
            Some(r),
        );
    }
}

/// Not a claim: the pack with one item selected and three picked as a group (a stack, a Keep
/// mark and a uses gauge among them), in each colour scheme at the high, middle and low of the
/// selection glow's breath, then with the group carried, into
/// `<PYREAL_UI_SHOTS>/select-glow-<scheme>-<phase>.png`. `PYREAL_MAP_DATS` gives the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_selection_glow_in_each_scheme_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::{Item, Target};
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_horizon::ui::panels::marks::Mark;
    use pyreal_horizon::ui::scheme::ColourScheme;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let kinds = [
        ("Long Sword", t::MELEE_WEAPON, 0x0600_10DA),
        ("Ruby", t::GEM, 0x0600_2025),
        ("Salvaged Iron", t::TINKERING_MATERIAL, 0x0600_2082),
        ("Emerald", t::GEM, 0x0600_2023),
        ("Sack", t::CONTAINER, 0x0600_1080),
    ];
    let item = |i: u32| {
        let (name, kind, icon) = kinds[i as usize % kinds.len()];
        Item {
            id: ObjectId(0x8000_0700 + i),
            name: name.into(),
            ac_icon: Some(icon),
            stack: Some(if kind == t::GEM { 25 } else { 1 }),
            decoration: Some(SlotDecoration {
                obj_type: kind,
                icon_id: icon,
                structure: if i == 7 { 30 } else { 0 },
                max_structure: if i == 7 { 100 } else { 0 },
                ..SlotDecoration::default()
            }),
            ..Item::default()
        }
    };
    let pack: Vec<Item> = (0..20).map(item).collect();
    let selected = pack[3].id;
    let group = [pack[1].id, pack[6].id, pack[7].id];
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: pack.clone(),
        pack_capacity: Some(102),
        burden: Some(0.4),
        target: Some(Target {
            id: selected,
            name: "Emerald".into(),
            ..Target::default()
        }),
        ..GameState::default()
    };
    // The breath's period, 2 pi over 3.5 radians a second, in frames at 60 a second.
    let period = 108;
    for scheme in ColourScheme::ALL {
        let options = pyreal_horizon::options::HorizonOptions {
            colour_scheme: scheme,
            ..Default::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), options),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, 0.0);
        h.frame(&state);
        h.ui.windows.picked = group.to_vec();
        h.ui.windows.marks.set(&pack[6], Some(Mark::Keep));
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Inventory)
                .map(|(_, r)| r)
                .expect("the inventory");
        let part = pyreal_horizon::draw::Rect::new(r.x - 6.0, r.y - 6.0, r.w + 12.0, 250.0);
        // The breath is highest a quarter of a period in, lowest three quarters in.
        let mut frames = 1;
        for (phase, at) in [
            ("high", period + 27),
            ("mid", period + 54),
            ("low", period + 81),
        ] {
            while frames < at {
                h.frame(&state);
                frames += 1;
            }
            write_part(
                &dir.join(format!("select-glow-{}-{phase}.png", scheme.word())),
                &h,
                &h.ui.art,
                Some(part),
            );
        }
        // The group carried: pressed on one of its items, then moved off it.
        let from =
            h.ui.drops
                .iter()
                .find(|(_, t)| {
                    matches!(
                        t,
                        Some(Drop::Target(
                            pyreal_client_contract::view::DropTarget::ItemListSlot { index: 6, .. }
                        ))
                    )
                })
                .map(|(r, _)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
                .expect("slot 6");
        h.move_to(from.0, from.1);
        h.press();
        h.frame(&state);
        h.move_to(from.0 + 70.0, from.1 + 60.0);
        h.frame(&state);
        h.frame(&state);
        write_part(
            &dir.join(format!("select-glow-{}-drag.png", scheme.word())),
            &h,
            &h.ui.art,
            Some(part),
        );
    }
}

/// Not a claim: the Report a Bug window in each state, into `<PYREAL_UI_SHOTS>/bug-report-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_bug_report_window_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::bug_report::{SentRow, Shown, Status, DESCRIPTION_LABEL};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::BugReport, 0.0);
    let settle_taking = |h: &mut Harness| {
        for _ in 0..30 {
            h.frame(&state);
        }
    };
    settle_taking(&mut h);
    let w = &mut h.ui.windows.bug_report;
    w.view.can_send = true;
    w.view.kept_days = 90;
    w.view.crash_log = Some("24 November at 14:02".into());
    w.view.automation_logs = true;
    w.view.sent = vec![
        SentRow {
            id: "R-7Q3KXM2D4A".into(),
            date: "22 November 2026".into(),
            title: "Trees flicker near the Holtburg meeting hall".into(),
        },
        SentRow {
            id: "R-BX4MD2Q7KA".into(),
            date: "24 November 2026".into(),
            title: "The map opens blank after a portal".into(),
        },
    ];
    settle_taking(&mut h);
    write(&dir.join("bug-report-empty.png"), &h, &art);
    for (label, text) in [
        ("Title", "Trees flicker near the Holtburg meeting hall"),
        (
            DESCRIPTION_LABEL,
            "When I run past the hall at dusk the trees behind it flicker between two shapes.",
        ),
    ] {
        let r =
            h.ui.windows
                .bug_report
                .controls
                .iter()
                .find(|(l, _)| l == label)
                .expect("the box")
                .1;
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.input.down[0] = true;
        h.input.pressed[0] = true;
        h.frame(&state);
        h.input.down[0] = false;
        h.input.released[0] = true;
        h.frame(&state);
        h.input.chars = text.chars().collect();
        h.frame(&state);
    }
    h.move_to(0.0, 0.0);
    settle_taking(&mut h);
    write(&dir.join("bug-report-writing.png"), &h, &art);
    for (name, status) in [
        ("sending", Status::Sending("the scene".into())),
        ("sent", Status::Sent("R-7Q3KXM2D4A".into())),
        (
            "failed",
            Status::Failed {
                message: "The Pyreal website did not respond. Check your connection and try again."
                    .into(),
                retry: true,
            },
        ),
    ] {
        h.ui.windows.bug_report.view.status = status;
        settle_taking(&mut h);
        write(&dir.join(format!("bug-report-{name}.png")), &h, &art);
    }
    h.ui.windows.bug_report.view.status = Status::Writing;
    h.ui.windows.bug_report.view.can_send = false;
    settle_taking(&mut h);
    write(&dir.join("bug-report-no-service.png"), &h, &art);
    h.ui.windows.bug_report.view.can_send = true;
    settle_taking(&mut h);
    for (label, name) in [("Show Details", "details"), ("Sent Reports", "sent-list")] {
        let r =
            h.ui.windows
                .bug_report
                .controls
                .iter()
                .find(|(l, _)| l == label)
                .expect("the button")
                .1;
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.input.down[0] = true;
        h.input.pressed[0] = true;
        h.frame(&state);
        h.input.down[0] = false;
        h.input.released[0] = true;
        h.frame(&state);
        h.move_to(0.0, 0.0);
        h.ui.windows.bug_report.view.shown = Some(Shown {
            details: "{\n  \"format\": 1,\n  \"client\": {\n    \"version\": \"0.4.0\",\n    \"build\": \"becdcd87a1b2\"\n  },\n  \"title\": \"Trees flicker near the Holtburg meeting hall\"\n}\n".into(),
            log: "2026-11-24T14:00:01.512Z  INFO pyreal::logging: log file ~/Library/Application Support/Pyreal/pyreal.log\n".into(),
            crash: Some("PANIC at 1795558000.1\n".into()),
            scene: Some("pyreal scene 1\nreport dereth report 1; loc 0xA9B4002A [142.374573 31.550867 94.005005] -0.996720 0 0 -0.080924\nplayer 0x50000001 \"Tester\" loc 0xA9B4002A [142.374573 31.550867 94.005005] -0.996720 0 0 -0.080924\nobjects 2, nearest first\n0x80001A2C \"Drudge Slinker\" wcid 940 setup 0x02000123 loc 0xA9B4002A [150.1 33.0 94.0] 1 0 0 0; 7.9 m; in view\n0x80001A31 \"Short Sword\" wcid 351 setup 0x020001A2 held by 0x80001A2C at 1; 7.9 m; in view\n".into()),
            automation: None,
        });
        settle_taking(&mut h);
        write(&dir.join(format!("bug-report-{name}.png")), &h, &art);
        let back =
            h.ui.windows
                .bug_report
                .controls
                .iter()
                .find(|(l, _)| l == "Back")
                .expect("Back")
                .1;
        h.move_to(back.x + back.w / 2.0, back.y + back.h / 2.0);
        h.input.down[0] = true;
        h.input.pressed[0] = true;
        h.frame(&state);
        h.input.down[0] = false;
        h.input.released[0] = true;
        h.frame(&state);
        h.move_to(0.0, 0.0);
    }
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_titles_and_the_enlightenment_planner_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{CharacterInfo, CharacterTitles, SlotDecoration};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let names = [
        "Adventurer",
        "Bane of the Olthoi",
        "Champion of Arwic",
        "Colosseum Champion",
        "Drudge Slayer",
        "Explorer",
        "Gladiator",
        "Hero of Hebian-To",
        "Mosswart Bane",
        "Paragon",
        "Reedshark Hunter",
        "Sentinel",
        "Swordsman",
        "Tusker Slayer",
    ];
    let mut info = CharacterInfo {
        innate: [100, 10, 100, 100, 10, 10],
        num_deaths: 14,
        encumbrance: 1_240,
        capacity: 3_000,
        augmentations: 3,
        age: Some(3 * 86_400 + 5 * 3_600 + 12 * 60),
        society_ranks: [1001, 0, 0],
        ..CharacterInfo::default()
    };
    for id in [333, 334, 335, 336] {
        info.aug_ints.insert(id, 10);
    }
    for id in [338, 339, 340, 342, 343] {
        info.aug_ints.insert(id, 5);
    }
    // Liam of Gelid's auras, some gems, and Temperance short of its five.
    for (id, n) in [
        (334, 5),
        (335, 7),
        (336, 3),
        (339, 0),
        (365, 8),
        (218, 3),
        (238, 2),
        (229, 1),
        (298, 1),
        (309, 1),
        (326, 1),
    ] {
        info.aug_ints.insert(id, n);
    }
    let state = GameState {
        in_world: true,
        luminance: (412_000, 1_500_000),
        name: "Tester".into(),
        level: 268,
        total_xp: 150_020_191_845,
        unassigned_xp: 4_120_550,
        pyreals: 48_210,
        titles: CharacterTitles {
            display: 5,
            titles: names
                .iter()
                .enumerate()
                .map(|(i, n)| (u32::try_from(i).unwrap_or(0) + 1, (*n).to_owned()))
                .collect(),
        },
        character_info: Some(info),
        main_pack: Some(pyreal_horizon::ui::game::Item {
            decoration: Some(SlotDecoration {
                items_capacity: 102,
                contained_items: 84,
                ..SlotDecoration::default()
            }),
            ..Default::default()
        }),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let rect = |h: &Harness, id: WindowId| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map(|(_, r)| r)
    };
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    h.frame(&state);
    for (step, file) in [(2, "character-profile.png"), (1, "character-titles.png")] {
        let snap = h.input.nav.last.clone();
        let bar = snap.tabs_in(snap.layers.len()).expect("the tabs");
        h.input.pad.tab_step = Some((bar, step));
        settle(&mut h, &state);
        write_part(&dir.join(file), &h, &art, rect(&h, WindowId::Character));
    }
    h.ui.windows.close(WindowId::Character);
    // The auras with one's tooltip, the gems, then a character with none of either.
    h.ui.windows.open(WindowId::Augmentations, 0.0);
    settle(&mut h, &state);
    let window = rect(&h, WindowId::Augmentations);
    let r = window.expect("the window");
    h.move_to(r.x + 120.0, r.y + 192.0);
    settle(&mut h, &state);
    write_part(&dir.join("augmentations-auras.png"), &h, &art, window);
    h.move_to(0.0, 0.0);
    let snap = h.input.nav.last.clone();
    let bar = snap.tabs_in(snap.layers.len()).expect("the tabs");
    h.input.pad.tab_step = Some((bar, 1));
    h.move_to(r.x + 120.0, r.y + 300.0);
    settle(&mut h, &state);
    write_part(&dir.join("augmentations-gems.png"), &h, &art, window);
    h.move_to(0.0, 0.0);
    h.input.pad.tab_step = Some((bar, -1));
    let mut none = state.clone();
    none.luminance = (0, 0);
    if let Some(c) = none.character_info.as_mut() {
        c.aug_ints.clear();
    }
    settle(&mut h, &none);
    write_part(&dir.join("augmentations-none.png"), &h, &art, window);
    h.ui.windows.close(WindowId::Augmentations);
    h.ui.windows.open(WindowId::Enlightenment, 0.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("enlightenment.png"),
        &h,
        &art,
        rect(&h, WindowId::Enlightenment),
    );
    // The servers with rules of their own, far past the usual five.
    for (server, times) in [("infinite-leaftide", 34), ("conquest", 12), ("jawntide", 5)] {
        let mut there = state.clone();
        there.server_id = Some(server.into());
        there.level = 277;
        there.total_xp = 199_000_000_000;
        if let Some(c) = there.character_info.as_mut() {
            c.enlightenment = Some(times);
        }
        // Drawn anew, so the level's rise is not on the picture.
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.frame(&there);
        h.ui.windows.open(WindowId::Enlightenment, 0.0);
        settle(&mut h, &there);
        write_part(
            &dir.join(format!("enlightenment-{server}.png")),
            &h,
            &art,
            rect(&h, WindowId::Enlightenment),
        );
    }
}

/// The Titles tab with a long list, scrolled a little and one title chosen, at the default size,
/// at 4K with the window's own scale and at 4K with the scale at 2, into
/// `<PYREAL_UI_SHOTS>/titles-<name>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_titles_tab_scrolled_at_each_scale_for_a_person_to_look_at() {
    use pyreal_client_contract::view::CharacterTitles;
    use pyreal_horizon::options::HorizonOptions;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut names: Vec<String> = [
        "Abhorrent Warrior",
        "AC Veteran",
        "Accursed",
        "Acidic Soul",
        "Acolyte of the Sea",
        "Adept Adventurer",
        "Adept Explorer",
        "Adventurer",
        "Aerbax Slayer",
        "Aerbax's Bane",
        "Bane of the Olthoi",
        "Champion of Arwic",
        "Drudge Slayer",
    ]
    .iter()
    .map(|n| (*n).to_owned())
    .collect();
    names.extend((1..=50).map(|i| format!("Zealot of the {i:02} Order")));
    let state = GameState {
        in_world: true,
        name: "+Ethangar".into(),
        level: 999,
        titles: CharacterTitles {
            display: 8,
            titles: names
                .iter()
                .enumerate()
                .map(|(i, n)| (u32::try_from(i).unwrap_or(0) + 1, n.clone()))
                .collect(),
        },
        ..GameState::default()
    };
    for (name, scale, screen) in [
        ("1080p", None, (1920.0, 1080.0)),
        ("4k", None, (3840.0, 2160.0)),
        ("4k-scale-2", Some(2.0), (3840.0, 2160.0)),
    ] {
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                HorizonOptions {
                    scale,
                    ..HorizonOptions::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen,
        };
        h.move_to(-50.0, -50.0);
        h.ui.windows.open(WindowId::Character, -1.0);
        h.frame(&state);
        h.frame(&state);
        let snap = h.input.nav.last.clone();
        let bar = snap.tabs_in(snap.layers.len()).expect("the tabs");
        h.input.pad.tab_step = Some((bar, 3));
        settle(&mut h, &state);
        // A wheel step down the list, then a click on the row under Adventurer.
        let snap = h.input.nav.last.clone();
        let first = snap
            .targets
            .iter()
            .find(|t| snap.list_of(t).is_some())
            .expect("the rows")
            .rect;
        h.move_to(first.x + 20.0, first.y + first.h / 2.0);
        h.input.wheel = -0.5;
        settle(&mut h, &state);
        let snap = h.input.nav.last.clone();
        let mut rows: Vec<_> = snap
            .targets
            .iter()
            .filter(|t| snap.list_of(t).is_some())
            .map(|t| t.rect)
            .collect();
        rows.sort_by(|a, b| a.y.total_cmp(&b.y));
        let pick = rows[4];
        h.move_to(pick.x + 20.0, pick.y + pick.h / 2.0);
        h.frame(&state);
        h.input.down[0] = true;
        h.input.pressed[0] = true;
        h.frame(&state);
        h.input.down[0] = false;
        h.input.released[0] = true;
        h.frame(&state);
        h.move_to(-50.0, -50.0);
        settle(&mut h, &state);
        let k = h.ui.layout_scale(h.screen);
        let rect =
            h.ui.windows
                .rects(k)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Character)
                .map(|(_, r)| r);
        write_part(&dir.join(format!("titles-{name}.png")), &h, &art, rect);
    }
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_experience_tracker_and_the_exp_tooltip_for_a_person_to_look_at() {
    use pyreal_client_contract::journal::QuestTimerView;
    use pyreal_horizon::ui::panels::tracker::Pin;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        level: 60,
        total_xp: 1_000_000,
        xp_this: Some(40_000),
        xp_next: Some(100_000),
        deaths: Some(3),
        luminance: (0, 1_000_000),
        clock: 100_000.0,
        ..GameState::default()
    };
    state.journal.quests = vec![QuestTimerView {
        name: "drudgehideoutkey".into(),
        title: "Drudge Hideout key".into(),
        min_delta: 72_000,
        ready_at: Some(state.clock + 8_040.0),
        ..QuestTimerView::default()
    }];
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.options.experience_tracker = true;
    // The pins are read for the character on the first frame; the pin goes in after.
    h.frame(&state);
    h.ui.windows
        .tracker
        .pin(Pin::Quest("drudgehideoutkey".into()), &state);
    // An hour and twelve minutes of hunting: a kill every twenty seconds, its experience a moment
    // later, a fellow's share now and then, and some luminance.
    let rates = &mut h.ui.windows.xp_tracker.rates;
    rates.follow(&state, 0.0, &[]);
    let mut t = 0.0;
    let mut n = 0u32;
    while t < 4_320.0 {
        t += 20.0;
        n += 1;
        rates.follow(&state, t, &["Drudge Prowler".to_owned()]);
        state.total_xp += 18_600 + u64::from(n % 7) * 300;
        state.luminance.0 += 180;
        if n.is_multiple_of(9) {
            state.total_xp += 4_000;
        }
        if n == 100 {
            state.deaths = Some(4);
        }
        rates.follow(&state, t + 1.0, &[]);
        state.total_xp += if n.is_multiple_of(9) { 8_000 } else { 0 };
        rates.follow(&state, t + 10.0, &[]);
    }
    state.xp_this = Some(52_000);
    h.ui.time = t + 12.0;
    settle(&mut h, &state);
    write_part(
        &dir.join("experience-tracker.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(1300.0, 0.0, 620.0, 640.0)),
    );
    // The pointer on the EXP bar, at the foot of the screen.
    h.move_to(W as f32 / 2.0, H as f32 - 14.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("exp-tooltip.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(560.0, 860.0, 800.0, 220.0)),
    );
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_spawns_tab_for_a_person_to_look_at() {
    use pyreal_horizon::ui::monsters::{Kind, LastCorpse, Loot, Monster, Place, Tally};
    use pyreal_horizon::ui::panels::JournalTab;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let wall = 1_763_380_800;
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        wall,
        coords: Some((40.8, 33.5)),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    let place = |ns: f32, ew: f32, times: u32, ago: u64| Place {
        ns,
        ew,
        dungeon: None,
        times,
        last: wall - ago,
    };
    let tally = |kind, hits, total, highest| Tally {
        kind,
        hits,
        total,
        highest,
    };
    let loot = |name: &str, found: u64, corpses: u32| Loot {
        name: name.into(),
        found,
        corpses,
    };
    let prowler = Monster {
        name: "Drudge Prowler".into(),
        first_seen: wall - 3 * 86_400,
        last_seen: wall,
        seen: 41,
        places: vec![
            place(40.8, 33.5, 28, 0),
            place(41.6, 32.2, 9, 3_600),
            place(39.9, 31.7, 3, 86_400),
            Place {
                dungeon: Some(0x01D9),
                ..place(41.9, 33.6, 1, 2 * 86_400)
            },
        ],
        kills: 37,
        paid_kills: 35,
        kill_xp: 35_000,
        kill_seconds: 147.0,
        timed_kills: 35,
        corpses: 30,
        pyreals: 1_204,
        pyreal_corpses: 26,
        most_pyreals: 112,
        loot: vec![
            loot("Peppermint Stick", 9, 9),
            loot("Brown Beans", 7, 6),
            loot("Drudge Charm", 4, 4),
            loot("Leather Gauntlets", 2, 2),
            loot("Academy Stamp", 2, 2),
            loot("Dagger", 1, 1),
        ],
        last_corpse: Some(LastCorpse {
            at: wall - 120,
            place: Some((40.8, 33.5)),
            items: vec![
                ("Pyreals".into(), 41),
                ("Peppermint Stick".into(), 1),
                ("Leather Gauntlets".into(), 1),
            ],
        }),
        dealt: vec![
            tally(Kind::Slash, 120, 1_680, 31),
            tally(Kind::Fire, 40, 880, 38),
            tally(Kind::Cold, 12, 180, 27),
        ],
        taken: vec![
            tally(Kind::Bludgeon, 61, 366, 14),
            tally(Kind::Slash, 27, 135, 11),
        ],
        your_blows: 120,
        it_evaded: 20,
        it_resisted: 3,
        its_blows: 88,
        you_evaded: 25,
        ..Monster::default()
    };
    let other = |name: &str, kills: u32, ago: u64| Monster {
        name: name.into(),
        kills,
        seen: 3,
        last_seen: wall - ago,
        ..Monster::default()
    };
    let m = &mut h.ui.windows.monsters.by_name;
    for x in [
        prowler,
        other("Drudge Skulker", 51, 120),
        other("Drudge Sorcerer", 9, 130),
        other("Mite Scion", 14, 5_000),
        other("Reedshark", 4, 9_000),
        other("Banderling Scout", 0, 90_000),
        other("Lugian Brawler", 2, 200_000),
        other("Young Banderling", 0, 720),
        other("Drudge Robber Baron", 1, 1_260),
        other("Chicken", 0, 740),
        other("Sandstone Golem", 2, 15_000),
        other("Old Bones", 1, 14_800),
    ] {
        m.insert(x.name.to_lowercase(), x);
    }
    if let Some(prowler) = m.get_mut("drudge prowler") {
        for (i, at) in [(40.8, 33.5), (40.82, 33.55), (40.78, 33.52)]
            .into_iter()
            .enumerate()
        {
            let at: (f32, f32) = at;
            pyreal_horizon::ui::spawns::record(
                &mut prowler.regions,
                at,
                wall - 60 * i as u64,
                true,
                None,
            );
        }
    }
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Spawns);
    settle(&mut h, &state);
    let rect = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Journal)
            .map(|(_, r)| r)
    };
    write_part(&dir.join("spawns-information.png"), &h, &art, rect(&h));
    h.ui.windows.show_monster_loot(true);
    settle(&mut h, &state);
    write_part(&dir.join("spawns-loot-drops.png"), &h, &art, rect(&h));
    // The map full: a sixth Show Spawn Regions is refused and told.
    h.ui.windows.show_monster_loot(false);
    for name in [
        "Drudge Skulker",
        "Drudge Sorcerer",
        "Mite Scion",
        "Reedshark",
        "Chicken",
    ] {
        h.ui.windows.monsters.picks.add(name, false).expect("room");
    }
    settle(&mut h, &state);
    let show =
        h.ui.windows
            .monster_buttons()
            .iter()
            .find(|(l, _)| *l == pyreal_horizon::ui::panels::monsters_tab::SHOW_REGIONS)
            .map(|(_, r)| *r)
            .expect("Show Spawn Regions");
    h.move_to(show.x + show.w / 2.0, show.y + show.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("spawns-map-full.png"), &h, &art, rect(&h));
    // Shown: the page's button takes it off again.
    h.ui.windows.monsters.picks.clear();
    h.ui.windows
        .monsters
        .picks
        .add("Drudge Prowler", false)
        .expect("room");
    settle(&mut h, &state);
    write_part(&dir.join("spawns-regions-shown.png"), &h, &art, rect(&h));
    // The things found lying on the ground.
    let ground = &mut h.ui.windows.monsters.ground;
    for (n, (name, at)) in [
        ("Wild Flower", (40.85, 33.52)),
        ("Wild Flower", (40.86, 33.53)),
        ("Mushroom", (41.2, 32.9)),
        ("Mushroom", (41.21, 32.9)),
        ("Mushroom", (39.9, 31.7)),
        ("Mushroom", (39.91, 31.71)),
        ("Brown Beans", (40.1, 33.0)),
        ("Brown Beans", (40.11, 33.0)),
    ]
    .into_iter()
    .enumerate()
    {
        let id = pyreal_primitives::ObjectId(u32::try_from(n).unwrap_or(0) + 1);
        ground.follow(&[(id, name, at)], wall - 600);
        ground.follow(&[], wall - 600);
    }
    h.ui.windows.show_ground_items(true);
    h.ui.windows.choose_monster("Mushroom");
    h.ui.windows
        .monsters
        .picks
        .add("Mushroom", true)
        .expect("room");
    settle(&mut h, &state);
    write_part(&dir.join("spawns-items.png"), &h, &art, rect(&h));
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_quest_timer_views_for_a_person_to_look_at() {
    use pyreal_client_contract::journal::QuestTimerView;
    use pyreal_horizon::ui::panels::JournalTab;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let clock = 10_000.0;
    let quest = |name: &str, title: &str, solves, max, ready: Option<f64>| QuestTimerView {
        name: name.into(),
        title: title.into(),
        solves,
        max_solves: max,
        min_delta: 72_000,
        ready_at: ready,
    };
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        clock,
        wall: 1_763_380_800,
        ..GameState::default()
    };
    state.journal.since = clock - 100.0;
    state.journal.quests_known = true;
    state.journal.quests_read = Some(state.wall - 240);
    state.journal.quests = vec![
        quest(
            "colosseum",
            "Colosseum",
            41,
            -1,
            Some(clock + 19.0 * 3_600.0 + 40.0 * 60.0),
        ),
        quest(
            "olthoisoldierkilltask",
            "Olthoi Soldier kill task",
            12,
            30,
            Some(clock + 26.0 * 3_600.0),
        ),
        quest("aerbaxdefeat", "Aerbax's Defeat", 3, -1, Some(clock - 30.0)),
        quest(
            "drudgehideoutkey",
            "Drudge Hideout key",
            7,
            -1,
            Some(f64::NEG_INFINITY),
        ),
        quest("academytraining", "Academy training", 1, 1, None),
        quest("mosswartkilltask", "Mosswart kill task", 30, 30, None),
    ];
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Timers);
    settle(&mut h, &state);
    let rect =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Journal)
            .map(|(_, r)| r);
    write_part(&dir.join("timers-running.png"), &h, &art, rect);
    if let Some(r) = rect {
        println!("journal window at {r:?}");
    }
}

/// Not a claim: the Dailies view of the DreamWeave window's Quests page, its timers read from a
/// made-up answer to `/myquests`, into `<PYREAL_UI_SHOTS>/dailies-*.png`: a row's tooltip, the
/// list from its top, scrolled on to its end, and Ready Now; and the Journal on DreamWeave.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_dreamweave_dailies_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::ChatLine;
    use pyreal_horizon::ui::panels::dreamweave::native::{DAILIES_VIEW, QUESTS_PAGE};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    // 2026-12-24 20:00 US Eastern.
    let wall: u64 = 1_798_160_400;
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        level: 285,
        clock: 10_000.0,
        wall,
        utc_offset: -6 * 3_600,
        server_id: Some("dreamweave".into()),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                rynthsuite: true,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    let dw = &mut h.ui.windows.dreamweave;
    (dw.page, dw.quest_view) = (QUESTS_PAGE, DAILIES_VIEW);
    for _ in 0..3 {
        h.frame(&state);
    }
    // The answer: timers with this long to run, counts, and the day's surveys.
    let timer = |name: &str, hours: f64, every: u64| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let last = wall - every + (hours * 3_600.0) as u64;
        format!("{name} - 3 solves ({last})\"\" -1 {every}")
    };
    let count = |name: &str, n: u32, of: i32| format!("{name} - {n} solves ({wall})\"\" {of} 0");
    let day = 72_000;
    let lines = [
        timer("holtburgunbiddendoor", 3.2, day),
        timer("shoushidrifttrophy", 0.0, day),
        count("shoushiunbiddendoorkills", 9, 15),
        timer("yaraqunbiddendoor", 16.5, day),
        timer("unansweredrookery", 0.0, day),
        timer("busydoorcomplete", 19.7, day),
        timer("rustingdoorcomplete", 0.0, day),
        timer("miscounteddoorcomplete", 0.0, day),
        count("miscounteddoortally", 14, 25),
        timer("firstpincomplete", 7.4, day),
        timer("ironsillmedium", 11.0, day),
        count("ironsilllightkills", 412, 1_000),
        count("ironsillheavykills", 250, 250),
        timer("lugiancitadelboss", 5.1, day),
        count("lugiancitadelbrutekills", 180, 500),
        timer("driftedcuratorturnin", 2.6, day),
        timer("huntcount_southaunwait", 0.0, day),
        count("huntcount_southaunaunrunner", 12, 50),
        count("huntcount_southauntask", 1, -1),
        timer("huntcount_northgolemwait", 14.2, day),
        timer("bluespireladderd1cleared", 9.5 * 24.0, 1_209_600),
        timer("bluespireladderd2cleared", 0.0, 1_209_600),
        count("dyndungeonsurveycount", 3, -1),
        format!(
            "dyndungeonsurveywindow - 3 solves ({})\"\" -1 0",
            wall - 3_600
        ),
        timer("pvpdailyfirstblooddone", 6.0, day),
        count("pvpdailybulwarkcount", 2, 5),
        timer("pvpdailyweeklybattlegroundsdone", 4.5 * 24.0, 604_800),
        count("pvpdailyweeklybattlegroundscount", 7, 20),
    ];
    state.new_chat = lines
        .iter()
        .map(|text| ChatLine {
            chat_type: 0,
            text: text.clone(),
            window: 0,
        })
        .collect();
    h.frame(&state);
    state.new_chat.clear();
    for _ in 0..90 {
        h.frame(&state);
    }
    // The window's own reads have nobody to answer here: they are let go before the pictures.
    for _ in 0..400 {
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
    }
    let rect =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::DreamWeave)
            .map(|(_, r)| r)
            .expect("the DreamWeave window");
    // The pointer on a row for its tooltip, then off the window.
    let tip =
        h.ui.windows
            .dailies_parts()
            .iter()
            .find(|(n, _)| n.starts_with("Unbidden Door, Shoushi"))
            .map(|(_, r)| *r)
            .expect("a row");
    h.move_to(tip.x + 60.0, tip.y + tip.h / 2.0);
    settle(&mut h, &state);
    write_part(&dir.join("dailies-tip.png"), &h, &art, None);
    h.move_to(rect.x - 40.0, rect.y - 40.0);
    settle(&mut h, &state);
    write_part(&dir.join("dailies-1.png"), &h, &art, Some(rect));
    for n in 2..=8 {
        h.move_to(rect.x + rect.w / 2.0, rect.y + rect.h * 0.6);
        h.frame(&state);
        h.input.wheel = -7.0;
        h.frame(&state);
        h.move_to(rect.x - 40.0, rect.y - 40.0);
        settle(&mut h, &state);
        write_part(&dir.join(format!("dailies-{n}.png")), &h, &art, Some(rect));
    }
    let ready =
        h.ui.windows
            .dailies_parts()
            .iter()
            .find(|(n, _)| n.starts_with("Ready Now"))
            .map(|(_, r)| *r)
            .expect("the view");
    h.move_to(ready.x + ready.w / 2.0, ready.y + ready.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(rect.x - 40.0, rect.y - 40.0);
    settle(&mut h, &state);
    write_part(&dir.join("dailies-ready.png"), &h, &art, Some(rect));
    println!("dreamweave window at {rect:?}");
    // The Journal beside it: its row of tabs has none for the dailies.
    h.ui.windows.close(WindowId::DreamWeave);
    h.ui.windows.open(WindowId::Journal, 0.0);
    settle(&mut h, &state);
    let journal =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Journal)
            .map(|(_, r)| r);
    write_part(&dir.join("dailies-journal.png"), &h, &art, journal);
}

/// Not a claim: the radar as the HUD draws it at Holtburg with its own art and the world map of
/// `PYREAL_MAP_DATS`, into `<PYREAL_UI_SHOTS>/radar.png`: off, then with the rings, the shapes and
/// Mini Map on, then zoomed out to four times its reach, then with Mini Map alone, still zoomed
/// out. No picture from above is given, so no land is drawn; the instrument after it draws that.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_radar_s_rings_markers_and_land_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::awareness::{MiniMap, RadarMarkers, RadarRings, Settings};
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_horizon::ui::panels::map::{spot_in, OVERVIEW_KEY};
    use pyreal_primitives::ObjectId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    let here = spot_in(0xA9B4_0003, 30.0, 70.0);
    let blip = |id: u32, dx: f32, dy: f32, kind: BlipKind, colour: u32| Blip {
        id: ObjectId(id),
        dx,
        dy,
        kind,
        colour,
        shape: 0,
        name: format!("Thing {id}"),
    };
    #[allow(clippy::cast_possible_truncation)]
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        radar_range: 75.0,
        here: Some(here),
        coords: Some((here.0 as f32, here.1 as f32)),
        blips: vec![
            blip(1, 18.0, 30.0, BlipKind::Creature, 0xFFFF_9600),
            blip(2, 26.0, 22.0, BlipKind::Selected, 0xFFFF_9600),
            blip(3, -34.0, 41.0, BlipKind::Creature, 0xFFFF_9600),
            blip(4, -48.0, -30.0, BlipKind::Player, 0xFFFF_FFFF),
            blip(5, 8.0, -52.0, BlipKind::Npc, 0xFFFF_FF00),
            blip(6, 14.0, -58.0, BlipKind::Npc, 0xFFFF_FF00),
            blip(7, -58.0, 6.0, BlipKind::Portal, 0xFFC0_70FF),
            blip(8, 55.0, 40.0, BlipKind::Item, 0xFFE0_E0E0),
            blip(9, -20.0, 60.0, BlipKind::Item, 0xFFE0_E0E0),
        ],
        targets: vec![blip(2, 26.0, 22.0, BlipKind::Creature, 0)],
        blip_bits: [(6, 0x200), (8, 0x2000), (9, 0x1000)]
            .into_iter()
            .map(|(id, b)| (ObjectId(id), b))
            .collect(),
        ..GameState::default()
    };
    state.target = Some(pyreal_horizon::ui::game::Target {
        id: ObjectId(2),
        name: "Thing 2".into(),
        ..Default::default()
    });
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    h.frame(&state);
    let start = std::time::Instant::now();
    while !h.ui.windows.map_view.is_ready() && start.elapsed().as_secs() < 90 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let _ = OVERVIEW_KEY;
    let all = Settings {
        radar_rings: RadarRings::Far,
        radar_markers: RadarMarkers::Shapes,
        mini_map: MiniMap::Outdoors,
        ..Settings::default()
    };
    let land = Settings {
        mini_map: MiniMap::Outdoors,
        ..Settings::default()
    };
    let radar = pyreal_horizon::draw::Rect::new(1640.0, 20.0, 270.0, 280.0);
    for (name, settings, zoom_out) in [
        ("radar-off", Settings::default(), false),
        ("radar-all", all, false),
        ("radar-all-out", all, true),
        ("radar-land", land, false),
    ] {
        h.ui.options.awareness = settings;
        if zoom_out {
            // The zoom out button, twice.
            for _ in 0..2 {
                h.move_to(1920.0 - 26.0 - 30.0 + 12.0, 44.0 + 196.0 - 32.0 + 12.0);
                h.frame(&state);
                h.press();
                h.frame(&state);
                h.release();
                h.frame(&state);
            }
        }
        for _ in 0..10 {
            h.frame(&state);
        }
        write_part(&dir.join(format!("{name}.png")), &h, &art, Some(radar));
    }
}

/// Not a claim: the radar at Holtburg following a waypoint, with Clear Waypoint under it, over the
/// world map of `PYREAL_MAP_DATS`, into `<PYREAL_UI_SHOTS>/radar-waypoint.png` with walking to a
/// place held back and `radar-waypoint-walk.png` with it on.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_radar_s_waypoint_buttons_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::map::spot_in;
    use pyreal_horizon::ui::waypoint::Waypoint;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    let here = spot_in(0xA9B4_0003, 30.0, 70.0);
    #[allow(clippy::cast_possible_truncation)]
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        radar_range: 75.0,
        here: Some(here),
        coords: Some((here.0 as f32, here.1 as f32)),
        ..GameState::default()
    };
    let radar = pyreal_horizon::draw::Rect::new(1640.0, 20.0, 270.0, 340.0);
    for name in ["radar-waypoint"] {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (1920.0, 1080.0),
        };
        h.frame(&state);
        h.ui.windows.waypoints.set(Waypoint {
            ns: here.0 + 0.5,
            ew: here.1 + 0.3,
            name: Some("Holtburg road".into()),
        });
        for _ in 0..10 {
            h.frame(&state);
        }
        write_part(&dir.join(format!("{name}.png")), &h, &art, Some(radar));
    }
}

/// The world map of `store`'s data, built now.
fn map_of(store: Arc<pyreal_dat::RetailDatStore>) -> Arc<pyreal_scene::world_map::WorldMap> {
    let built = pyreal_scene::world_map::MapBuild::start(store, false).wait();
    built.expect("the map builds").map
}

/// Not a claim: the radar over the world map, into `<PYREAL_UI_SHOTS>/radar-land-full.png` and
/// `-near`, `-wide`, `-wider` and `-widest` (zoomed out one to four times), about
/// `PYREAL_UI_RADAR_AT` (default Holtburg's "A9B4:96:60"). `PYREAL_MAP_DATS` names the data files.
/// A waypoint lies 500 m off, the player's corpse 900 m off and their summon 12 m off.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_radar_over_the_map_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::awareness::{MiniMap, RadarRings, Settings};
    use pyreal_horizon::ui::corpse::Corpse;
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_horizon::ui::panels::map::spot_in;
    use pyreal_horizon::ui::waypoint::Waypoint;
    use pyreal_primitives::ObjectId;
    use pyreal_scene::world_map::Built;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let place = env("PYREAL_UI_RADAR_AT").unwrap_or_else(|| "A9B4:96:60".into());
    let parts: Vec<&str> = place.split(':').collect();
    let block = u32::from_str_radix(parts[0], 16).expect("a landblock");
    let (x, y): (f32, f32) = (parts[1].parse().expect("x"), parts[2].parse().expect("y"));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // LINT-OK: 1 to 64.
    let cell = block << 16 | ((x / 24.0) as u32 * 8 + (y / 24.0) as u32 + 1);
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let store = Arc::new(store);
    art.set_ac_store(Arc::clone(&store));
    let map = map_of(store);
    let here = spot_in(cell, x, y);
    let blip = |id: u32, dx: f32, dy: f32, kind: BlipKind, colour: u32| Blip {
        id: ObjectId(id),
        dx,
        dy,
        kind,
        colour,
        shape: 0,
        name: format!("Thing {id}"),
    };
    let radar = pyreal_horizon::draw::Rect::new(1640.0, 20.0, 270.0, 280.0);
    let zooms = [
        ("full", 0),
        ("near", 1),
        ("wide", 2),
        ("wider", 3),
        ("widest", 4),
    ];
    for (reach, zoom_outs) in zooms {
        #[allow(clippy::cast_possible_truncation)]
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            radar_range: 75.0,
            here: Some(here),
            cell: Some(cell),
            local: Some((x, y, 0.0)),
            coords: Some((here.0 as f32, here.1 as f32)),
            blips: vec![
                blip(1, 18.0, 30.0, BlipKind::Creature, 0xFFFF_9600),
                blip(3, -34.0, 41.0, BlipKind::Creature, 0xFFFF_9600),
                blip(4, -48.0, -30.0, BlipKind::Player, 0xFFFF_FFFF),
                blip(5, 8.0, -52.0, BlipKind::Npc, 0xFFFF_FF00),
                blip(7, -58.0, 6.0, BlipKind::Portal, 0xFFC0_70FF),
                blip(8, 55.0, 40.0, BlipKind::Item, 0xFFE0_E0E0),
            ],
            pets_near: [(ObjectId(9), true)].into(),
            radar_pets: vec![blip(9, 9.0, -8.0, BlipKind::Creature, 0xFFFF_9600)],
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (1920.0, 1080.0),
        };
        h.ui.options.awareness = Settings {
            mini_map: MiniMap::Outdoors,
            radar_rings: RadarRings::Far,
            ..Settings::default()
        };
        // The first frame loads the character's own; then these, north and east of them, metres.
        h.ui.windows.map_view.show(Built {
            map: Arc::clone(&map),
            overview: None,
        });
        h.frame(&state);
        let off = |north: f64, east: f64| (here.0 + north / 240.0, here.1 + east / 240.0);
        let (ns, ew) = off(400.0, 300.0);
        h.ui.windows.waypoints.set(Waypoint { ns, ew, name: None });
        let (ns, ew) = off(-350.0, -830.0);
        h.ui.windows.waypoints.corpse.mark(
            Corpse {
                ns,
                ew,
                in_dungeon: false,
                cell: None,
                z: None,
            },
            0.0,
        );
        h.frame(&state);
        for _ in 0..zoom_outs {
            h.move_to(1920.0 - 26.0 - 30.0 + 12.0, 44.0 + 196.0 - 32.0 + 12.0);
            h.frame(&state);
            h.press();
            h.frame(&state);
            h.release();
            h.frame(&state);
        }
        for _ in 0..5 {
            h.frame(&state);
        }
        assert!(h.ui.hud.radar_ground_drawn(), "the map under the radar");
        write_part(
            &dir.join(format!("radar-land-{reach}.png")),
            &h,
            &art,
            Some(radar),
        );
    }
}

/// Not a claim: the health bars in the names over creatures, into
/// `<PYREAL_UI_SHOTS>/health-bars.png`: the selected Flamma assessed, with three of the player's
/// debuffs on it, a Mosswart that hit the player with the share it had when last selected, a
/// Drudge with its name alone, and the player's own bars. `PYREAL_MAP_DATS` names the data files
/// the spells' icons and times come from; `PYREAL_UI_BACKDROP` the world under it.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_health_bars_over_a_creature_for_a_person_to_look_at() {
    use pyreal_client_model::chat::text_type;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::{Rect, Spot};
    use pyreal_horizon::ui::awareness::{HealthBars, Settings};
    use pyreal_horizon::ui::game::{BlipKind, ChatLine, Nameplate, Relation, Target, Vital};
    use pyreal_horizon::ui::plates::Assessed;
    use pyreal_primitives::ObjectId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let mut h = Harness::with_built_in_art();
    let art = Arc::clone(&h.ui.art);
    art.set_ac_store(Arc::new(store));
    let (flamma, moss, drudge) = (
        ObjectId(0x8300_0801),
        ObjectId(0x8300_0802),
        ObjectId(0x8300_0803),
    );
    let plate = |id, name: &str, x: f32, y: f32, kind, selected| Nameplate {
        id,
        name: name.into(),
        x,
        y,
        kind,
        selected,
        bounds: Rect::new(x - 40.0, y, 80.0, 200.0),
        distance: Some(12.0),
        nearness: 1.0,
    };
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        radar_range: 75.0,
        health: Vital {
            current: 410,
            max: 500,
        },
        stamina: Vital {
            current: 300,
            max: 470,
        },
        mana: Vital {
            current: 180,
            max: 400,
        },
        target: Some(Target {
            id: moss,
            name: "Mosswart Mudstomper".into(),
            relation: Relation::Hostile,
            health: Some(0.35),
            ..Target::default()
        }),
        nameplates: vec![
            plate(flamma, "Flamma", 957.0, 486.0, BlipKind::Creature, false),
            plate(
                moss,
                "Mosswart Mudstomper",
                520.0,
                470.0,
                BlipKind::Selected,
                true,
            ),
            plate(
                drudge,
                "Drudge Ravener",
                1380.0,
                440.0,
                BlipKind::Creature,
                false,
            ),
        ],
        ..GameState::default()
    };
    state.assessed.insert(
        flamma,
        Assessed {
            max_health: Some(190),
            level: Some(48),
        },
    );
    state.assessed.insert(
        moss,
        Assessed {
            max_health: None,
            level: Some(30),
        },
    );
    h.ui.options.awareness = Settings {
        health_bars: HealthBars::All,
        own_bars: true,
        ..Settings::default()
    };
    // The Mosswart selected first, then Flamma, which the player debuffs and is hit by.
    for _ in 0..5 {
        h.frame(&state);
    }
    state.target = Some(Target {
        id: flamma,
        name: "Flamma".into(),
        relation: Relation::Engaged,
        health: Some(0.62),
        level: Some(48),
        ..Target::default()
    });
    for (i, p) in state.nameplates.iter_mut().enumerate() {
        p.selected = i == 0;
        p.kind = if i == 0 {
            BlipKind::Selected
        } else {
            BlipKind::Creature
        };
    }
    for (ty, text) in [
        (
            text_type::MAGIC,
            "You cast Fire Vulnerability Other VI on Flamma",
        ),
        (text_type::MAGIC, "You cast Imperil Other VI on Flamma"),
        (text_type::MAGIC, "You cast Slowness Other VI on Flamma"),
        (
            text_type::COMBAT_ENEMY,
            "Mosswart Mudstomper hits your leg for 12 points of bludgeoning damage!",
        ),
    ] {
        state.new_chat = vec![ChatLine {
            chat_type: u8::try_from(ty).expect("a chat type"),
            text: text.into(),
            window: 0,
        }];
        h.frame(&state);
    }
    state.new_chat.clear();
    for _ in 0..120 {
        h.frame(&state);
    }
    h.list.follow(|id, _| {
        let p = state.nameplates.iter().find(|p| p.id == id)?;
        Some(Spot::at(p.x, p.y))
    });
    write(&dir.join("health-bars.png"), &h, &art);
}

/// Not a claim: the health DreamWeave sends, read from its bytes, over the screenshot library's
/// `graveyard-candles` monsters with All Nearby, into `<PYREAL_UI_SHOTS>/sent-healths.png`: the
/// Champion selected with the server's own answer for it, a rat never named and so full, the
/// others hurt. `PYREAL_UI_BACKDROP` puts that shot at 1920x1080 under them.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS"]
fn draw_the_healths_dreamweave_sends_for_a_person_to_look_at() {
    use pyreal_horizon::draw::{Rect, Spot};
    use pyreal_horizon::ui::awareness::{HealthBars, Settings};
    use pyreal_horizon::ui::game::{BlipKind, Nameplate, Relation, Target};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS").filter(|v| !v.is_empty()) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut h = Harness::with_built_in_art();
    let art = Arc::clone(&h.ui.art);
    // Each monster, where its head is in the shot, and its percent as sent.
    let monsters: [(&str, f32, f32, Option<u8>); 5] = [
        ("Pyre Champion", 1019.0, 368.0, Some(62)),
        ("Pyre Minion", 531.0, 340.0, Some(75)),
        ("Pyre Minion", 1392.0, 384.0, Some(31)),
        ("Grave Rat", 682.0, 538.0, None),
        ("Grave Rat", 1241.0, 592.0, Some(8)),
    ];
    let ids = (0x8300_0A00u32..).map(ObjectId);
    let mut sent = vec![1, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0];
    let mut nameplates = Vec::new();
    for (id, (name, x, y, percent)) in ids.zip(monsters) {
        if let Some(percent) = percent {
            sent.extend(id.0.to_le_bytes());
            sent.push(percent);
        }
        let selected = nameplates.is_empty();
        nameplates.push(Nameplate {
            id,
            name: name.into(),
            x,
            y,
            kind: if selected {
                BlipKind::Selected
            } else {
                BlipKind::Creature
            },
            selected,
            bounds: Rect::new(x - 40.0, y, 80.0, 200.0),
            distance: Some(8.0),
            nearness: 1.0,
        });
    }
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        radar_range: 75.0,
        target: Some(Target {
            id: nameplates[0].id,
            name: "Pyre Champion".into(),
            relation: Relation::Hostile,
            health: Some(0.62),
            ..Target::default()
        }),
        nameplates,
        ..GameState::default()
    };
    let mut model = pyreal_client_model::World::new();
    assert!(model.server_feed.healths.receive_dreamweave(&sent));
    pyreal_horizon::state::take_healths(&mut state, &model);
    h.ui.options.awareness = Settings {
        health_bars: HealthBars::All,
        ..Settings::default()
    };
    h.move_to(-100.0, -100.0);
    settle(&mut h, &state);
    h.list.follow(|id, _| {
        let p = state.nameplates.iter().find(|p| p.id == id)?;
        Some(Spot::at(p.x, p.y))
    });
    write(&dir.join("sent-healths.png"), &h, &art);
}

/// Not a claim: two Drudge Ravener with health bars, into
/// `<PYREAL_UI_SHOTS>/namesake-debuffs.png`: the left one selected and debuffed three times, then
/// the right one selected. `PYREAL_MAP_DATS` names the data files the spells come from.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_two_namesakes_with_one_debuffed_for_a_person_to_look_at() {
    use pyreal_client_model::chat::text_type;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::{Rect, Spot};
    use pyreal_horizon::ui::awareness::{HealthBars, Settings};
    use pyreal_horizon::ui::game::{BlipKind, ChatLine, Nameplate, Relation, Target};
    use pyreal_primitives::ObjectId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let mut h = Harness::with_built_in_art();
    let art = Arc::clone(&h.ui.art);
    art.set_ac_store(Arc::new(store));
    let (left, right) = (ObjectId(0x8300_0811), ObjectId(0x8300_0812));
    let plate = |id, x: f32, selected| Nameplate {
        id,
        name: "Drudge Ravener".into(),
        x,
        y: 470.0,
        kind: if selected {
            BlipKind::Selected
        } else {
            BlipKind::Creature
        },
        selected,
        bounds: Rect::new(x - 40.0, 470.0, 80.0, 200.0),
        distance: Some(12.0),
        nearness: 1.0,
    };
    let target = |id, health| Target {
        id,
        name: "Drudge Ravener".into(),
        relation: Relation::Engaged,
        health: Some(health),
        ..Target::default()
    };
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        radar_range: 75.0,
        target: Some(target(left, 0.6)),
        nameplates: vec![plate(left, 700.0, true), plate(right, 1220.0, false)],
        ..GameState::default()
    };
    h.ui.options.awareness = Settings {
        health_bars: HealthBars::All,
        ..Settings::default()
    };
    for _ in 0..5 {
        h.frame(&state);
    }
    for text in [
        "You cast Fire Vulnerability Other VI on Drudge Ravener",
        "You cast Imperil Other VI on Drudge Ravener",
        "You cast Slowness Other VI on Drudge Ravener",
    ] {
        state.new_chat = vec![ChatLine {
            chat_type: u8::try_from(text_type::MAGIC).expect("a chat type"),
            text: text.into(),
            window: 0,
        }];
        h.frame(&state);
    }
    state.new_chat.clear();
    state.target = Some(target(right, 0.9));
    state.nameplates = vec![plate(left, 700.0, false), plate(right, 1220.0, true)];
    for _ in 0..120 {
        h.frame(&state);
    }
    h.list.follow(|id, _| {
        let p = state.nameplates.iter().find(|p| p.id == id)?;
        Some(Spot::at(p.x, p.y))
    });
    write(&dir.join("namesake-debuffs.png"), &h, &art);
}

/// Not a claim: three Drudge Ravener with the debuffs a world sent (DreamWeave), the first
/// selected with nine, the others with two and one that has no end, into
/// `<PYREAL_UI_SHOTS>/sent-debuffs.png`. `PYREAL_MAP_DATS` names the data files the spells come
/// from.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_debuffs_a_world_sent_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::{Rect, Spot};
    use pyreal_horizon::ui::game::{BlipKind, Nameplate, Relation, Target};
    use pyreal_primitives::ObjectId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.options.scale = Some(1.0);
    let mid = h.screen.0 / 2.0;
    let plate = |i: u32, x: f32| Nameplate {
        id: ObjectId(0x8300_0811 + i),
        name: "Drudge Ravener".into(),
        x,
        y: 330.0,
        kind: if i == 0 {
            BlipKind::Selected
        } else {
            BlipKind::Creature
        },
        selected: i == 0,
        bounds: Rect::new(x - 40.0, 330.0, 80.0, 200.0),
        distance: Some(12.0),
        nearness: 1.0,
    };
    let nine = [1108, 1327, 1420, 1396, 1343, 285, 526, 1065, 1089];
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        radar_range: 75.0,
        target: Some(Target {
            id: ObjectId(0x8300_0811),
            name: "Drudge Ravener".into(),
            relation: Relation::Engaged,
            level: Some(30),
            health: Some(0.6),
            ..Target::default()
        }),
        nameplates: vec![plate(0, mid), plate(1, mid - 210.0), plate(2, mid + 210.0)],
        debuff_feed: Some(
            [
                (
                    ObjectId(0x8300_0811),
                    (1u32..)
                        .zip(nine)
                        .map(|(i, spell)| (spell, Some(f64::from(i) * 25.0)))
                        .collect(),
                ),
                (
                    ObjectId(0x8300_0812),
                    vec![(1108, Some(40.0)), (1327, Some(150.0))],
                ),
                (ObjectId(0x8300_0813), vec![(1327, None)]),
            ]
            .into(),
        ),
        ..GameState::default()
    };
    h.move_to(-100.0, -100.0);
    settle(&mut h, &state);
    h.list.follow(|id, _| {
        let p = state.nameplates.iter().find(|p| p.id == id)?;
        Some(Spot::at(p.x, p.y))
    });
    let part = Rect::new(mid - 330.0, 10.0, 660.0, 360.0);
    write_part(&dir.join("sent-debuffs.png"), &h, &art, Some(part));
}

/// Not a claim: a Drudge Ravener selected with none, four and many of the player's debuffs on it,
/// under the target bar and over its name, at interface scales 1, 1.5 and 2 (or `PYREAL_UI_SCALE`
/// alone), into `<PYREAL_UI_SHOTS>/target-debuffs-<count>-<scale>.png`, and the tooltip over the
/// third of four, `target-debuffs-tip-<scale>.png`. `PYREAL_MAP_DATS` names the data files the
/// spells come from.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_target_bar_s_debuffs_for_a_person_to_look_at() {
    use pyreal_client_model::chat::text_type;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::{Rect, Spot};
    use pyreal_horizon::ui::game::{BlipKind, ChatLine, Nameplate, Relation, Target};
    use pyreal_primitives::ObjectId;
    const SPELLS: [&str; 28] = [
        "Fire Vulnerability Other VI",
        "Imperil Other VI",
        "Slowness Other VI",
        "Clumsiness Other VI",
        "Feeblemind Other VI",
        "Weakness Other VI",
        "Frailty Other VI",
        "Acid Vulnerability Other VI",
        "Cold Vulnerability Other VI",
        "Lightning Vulnerability Other VI",
        "Blade Vulnerability Other VI",
        "Bludgeoning Vulnerability Other VI",
        "Piercing Vulnerability Other VI",
        "Magic Yield Other VI",
        "Vulnerability Other VI",
        "Defenselessness Other VI",
        "Bafflement Other VI",
        "Magic Resistance Other VI",
        "Fester Other VI",
        "Mana Depletion Other VI",
        "Light Weapon Ineptitude Other VI",
        "Heavy Weapon Ineptitude Other VI",
        "Finesse Weapon Ineptitude Other VI",
        "Missile Weapon Ineptitude Other VI",
        "Creature Enchantment Ineptitude Other VI",
        "Life Magic Ineptitude Other VI",
        "War Magic Ineptitude Other VI",
        "Item Enchantment Ineptitude Other VI",
    ];
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    // `PYREAL_SPELLS`, comma separated, in place of the list.
    let named = env("PYREAL_SPELLS");
    let spells: Vec<&str> = named
        .as_deref()
        .map_or_else(|| SPELLS.to_vec(), |s| s.split(',').collect());
    let counts = match &named {
        Some(_) => vec![(spells.len(), false)],
        None => vec![(0, false), (4, false), (SPELLS.len(), false), (4, true)],
    };
    let steps: Vec<f32> = env("PYREAL_UI_SCALE")
        .and_then(|v| v.parse().ok())
        .map_or_else(|| vec![1.0, 1.5, 2.0], |s| vec![s]);
    let ravener = ObjectId(0x8300_0811);
    let cast = |h: &mut Harness, state: &mut GameState, spells: &[&str]| {
        state.new_chat = spells
            .iter()
            .map(|name| ChatLine {
                chat_type: u8::try_from(text_type::MAGIC).expect("a chat type"),
                text: format!("You cast {name} on Drudge Ravener"),
                window: 0,
            })
            .collect();
        h.frame(state);
        state.new_chat.clear();
    };
    for step in steps {
        for &(count, tip) in &counts {
            let mut h = Harness {
                ui: HorizonUi::new(Arc::clone(&art), Default::default()),
                list: DrawList::default(),
                input: InputFrame::default(),
                screen: (W as f32 * step, H as f32 * step),
            };
            h.ui.options.scale = Some(step);
            let mid = h.screen.0 / 2.0;
            let mut state = GameState {
                in_world: true,
                connected: true,
                name: "Tester".into(),
                radar_range: 75.0,
                target: Some(Target {
                    id: ravener,
                    name: "Drudge Ravener".into(),
                    relation: Relation::Engaged,
                    level: Some(30),
                    health: Some(0.6),
                    ..Target::default()
                }),
                nameplates: vec![Nameplate {
                    id: ravener,
                    name: "Drudge Ravener".into(),
                    x: mid,
                    y: 330.0 * step,
                    kind: BlipKind::Selected,
                    selected: true,
                    bounds: Rect::new(mid - 40.0 * step, 330.0 * step, 80.0 * step, 200.0),
                    distance: Some(12.0),
                    nearness: 1.0,
                }],
                ..GameState::default()
            };
            h.move_to(-100.0, -100.0);
            settle(&mut h, &state);
            // Half cast a minute and a half before the rest, so the timers differ.
            let (early, late) = spells[..count].split_at(count / 2);
            cast(&mut h, &mut state, early);
            let apart = if named.is_some() { 300 } else { 5400 };
            for _ in 0..apart {
                h.frame(&state);
            }
            cast(&mut h, &mut state, late);
            settle(&mut h, &state);
            let shown =
                h.ui.hud
                    .plates
                    .debuffs_on(ravener, &state, h.ui.hud.awareness, h.ui.time);
            eprintln!("{count} cast at scale {step}: {} shown", shown.len());
            let name = if tip {
                let r = h.ui.hud.target_debuff_rects(shown.len(), step, h.screen)[2];
                h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
                settle(&mut h, &state);
                format!("target-debuffs-tip-{step:.2}.png")
            } else {
                format!("target-debuffs-{count}-{step:.2}.png")
            };
            h.list.follow(|id, _| {
                let p = state.nameplates.iter().find(|p| p.id == id)?;
                Some(Spot::at(p.x, p.y))
            });
            let part = Rect::new(mid - 330.0 * step, 10.0 * step, 660.0 * step, 360.0 * step);
            write_part(&dir.join(name), &h, &art, Some(part));
        }
    }
}

/// Not a claim: the player's Mule and summon, another player's Mule and summon, monsters, people
/// and players in one room of Holtburg Dungeon, from the data files `PYREAL_MAP_DATS` names, into
/// `<PYREAL_UI_SHOTS>/pets-map.png` and, on the radar, `pets-radar-modern.png`,
/// `pets-radar-classic.png` and `pets-radar-before.png` (without them), each `-outdoors` too.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_mules_and_summons_on_the_radar_and_the_dungeon_map_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::awareness::{classic_look, mark_of, RadarMarkers};
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_primitives::ObjectId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let floors = pyreal_horizon::ui::dungeon::read_floors(&store, 0x01F6, 0x0100)
        .expect("Holtburg Dungeon's rooms");
    let level = floors.levels.len().saturating_sub(3);
    let rooms = floors.rooms_on(level);
    let room = rooms[rooms.len() / 2];
    let (x, y, z) = floors.spot_in(room).expect("the room's floor");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    let blip = |id: u32, dx: f32, dy: f32, kind: BlipKind, name: &str| {
        let (shape, colour) = classic_look(mark_of(kind, 0, false));
        Blip {
            id: ObjectId(id),
            dx,
            dy,
            kind,
            colour,
            shape: shape as u8,
            name: name.into(),
        }
    };
    let pets = vec![
        blip(1, -6.0, 5.0, BlipKind::Npc, "Tester's Mule"),
        blip(2, 6.0, 5.0, BlipKind::Creature, "Tester's Wisp"),
        blip(3, -6.0, -6.0, BlipKind::Npc, "Borin's Mule"),
        blip(4, 6.0, -6.0, BlipKind::Creature, "Borin's Golem"),
    ];
    let blips = vec![
        blip(5, 11.0, 7.0, BlipKind::Creature, "Drudge Skulker"),
        blip(6, 9.0, 11.0, BlipKind::Creature, "Drudge Slinker"),
        blip(7, -11.0, 2.0, BlipKind::Npc, "Town Crier"),
        blip(8, -10.0, -9.0, BlipKind::Player, "Borin"),
    ];
    let before = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "test:1".into(),
        in_dungeon: true,
        cell: Some(0x01F6_0000 | u32::from(room)),
        local: Some((x, y, z + 0.5)),
        radar_range: 25.0,
        targets: pets.iter().chain(&blips).cloned().collect(),
        blips,
        ..GameState::default()
    };
    let after = GameState {
        pets_near: [(1, true), (2, true), (3, false), (4, false)]
            .map(|(id, own)| (ObjectId(id), own))
            .into(),
        radar_pets: pets,
        ..before.clone()
    };
    let scale = 1.25;
    for outdoors in [false, true] {
        for (name, state, markers) in [
            ("before", &before, RadarMarkers::Shapes),
            ("modern", &after, RadarMarkers::Shapes),
            ("classic", &after, RadarMarkers::Game),
        ] {
            let mut state = state.clone();
            let mut end = "";
            if outdoors {
                let here = pyreal_horizon::ui::panels::map::spot_in(0xA9B4_0003, 30.0, 70.0);
                state.in_dungeon = false;
                state.cell = Some(0xA9B4_0003);
                state.here = Some(here);
                end = "-outdoors";
            }
            let mut h = Harness {
                ui: HorizonUi::new(
                    Arc::clone(&art),
                    pyreal_horizon::options::HorizonOptions {
                        scale: Some(scale),
                        ..Default::default()
                    },
                ),
                list: DrawList::default(),
                input: InputFrame::default(),
                screen: (1920.0, 1080.0),
            };
            h.ui.options.awareness.radar_markers = markers;
            h.frame(&state);
            let start = std::time::Instant::now();
            while !outdoors
                && h.ui.windows.dungeon.floors.is_none()
                && start.elapsed().as_secs() < 60
            {
                h.frame(&state);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            for _ in 0..10 {
                h.frame(&state);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let radar = pyreal_horizon::draw::Rect::new(1620.0, 20.0, 300.0, 320.0);
            write_part(
                &dir.join(format!("pets-radar-{name}{end}.png")),
                &h,
                &art,
                Some(radar),
            );
            if name == "modern" && !outdoors {
                h.ui.windows.open(WindowId::Map, 0.0);
                h.ui.windows.dungeon.sight.zoom = 5.0;
                for _ in 0..30 {
                    h.frame(&state);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                let map =
                    h.ui.windows
                        .rects(scale)
                        .into_iter()
                        .find(|(id, _)| *id == WindowId::Map)
                        .map(|(_, r)| r);
                write_part(&dir.join("pets-map.png"), &h, &art, map);
            }
        }
    }
}

/// Not a claim: the dungeons `PYREAL_DUNGEONS` names (`00D0:0214`, a landblock and the cell stood
/// in, by commas) on the Map's Dungeon tab a level at a time, then on the Dungeon Map, the Navigation
/// window and the radar, from the data files `PYREAL_MAP_DATS` names, into
/// `<PYREAL_UI_SHOTS>/dungeon-<landblock>-<level or map>.png`, with how long each level took to read
/// and to paint: with Spoilers on, or off with the ways to the cells `PYREAL_DUNGEON_WALK` names
/// walked (`-fog`). `PYREAL_MAP_SIZE` is the Map's size (`1000x1000`).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS, PYREAL_MAP_DATS and PYREAL_DUNGEONS"]
fn draw_dungeons_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats), Some(list)) = (
        env("PYREAL_UI_SHOTS"),
        env("PYREAL_MAP_DATS"),
        env("PYREAL_DUNGEONS"),
    ) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = Arc::new(
        pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open"),
    );
    let size = env("PYREAL_MAP_SIZE")
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((1000.0f32, 1000.0f32));
    let walk = env("PYREAL_DUNGEON_WALK").unwrap_or_default();
    for one in list.split(',') {
        let (block, start) = one.split_once(':').expect("a landblock and a cell");
        let hex = |s: &str| u16::from_str_radix(s, 16).expect("four hex digits");
        let (id, block, start) = (block, hex(block), hex(start));
        let pieces = pyreal_horizon::pieces::Pieces::built_in();
        let text = std::str::from_utf8(pieces.get("dungeons-eor.tsv").expect("the list"));
        let places = pyreal_horizon::ui::dungeon_marks::read(text.expect("text"), block);
        let began = std::time::Instant::now();
        let floors = pyreal_horizon::ui::dungeon::read_floors_through(
            &store,
            block,
            start,
            &pyreal_horizon::ui::dungeon_marks::ways(&places, block),
        )
        .expect("the dungeon's rooms");
        let read = began.elapsed();
        let art = Arc::new(Art::new(Arc::new(
            pyreal_horizon::pieces::Pieces::built_in(),
        )));
        art.set_ac_store(Arc::clone(&store));
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                pyreal_horizon::options::HorizonOptions {
                    scale: Some(1.0),
                    rynthsuite: true,
                    awareness: pyreal_horizon::ui::awareness::Settings {
                        spoilers: walk.is_empty(),
                        mini_map: pyreal_horizon::ui::awareness::MiniMap::Dungeons,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (size.0 + 200.0, size.1 + 200.0),
        };
        let (x, y, z) = floors.spot_in(start).unwrap_or((0.0, 0.0, 0.0));
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            address: "test:1".into(),
            in_dungeon: true,
            cell: Some(u32::from(block) << 16 | u32::from(start)),
            local: Some((x, y, z + 0.5)),
            ..GameState::default()
        };
        h.frame(&state);
        let wait = std::time::Instant::now();
        while h.ui.windows.dungeon.floors.is_none() && wait.elapsed().as_secs() < 60 {
            h.frame(&state);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        h.ui.windows.sizes.give(WindowId::Map, Some(size));
        h.ui.windows.open(WindowId::Map, 0.0);
        let (w, s, e, n) = floors.bounds;
        // Spoilers on, or off with the ways to the cells `PYREAL_DUNGEON_WALK` names walked.
        let mut state = state;
        for to in walk.split(',').filter(|w| !w.is_empty()).map(hex) {
            let you = state.standing().expect("a place to stand");
            for d in floors.way(you, to, None) {
                state.cell = Some(u32::from(block) << 16 | u32::from(d.to));
                let (x, y, z) = floors.spot_in(d.to).unwrap_or((d.out.0, d.out.1, 0.0));
                state.local = Some((x, y, z + 0.5));
                h.frame(&state);
            }
        }
        let player = h.ui.windows.dungeon.level_of_player(state.cell, 0.0);
        let open = h.ui.windows.dungeon.levels_open(&floors, player);
        for level in open {
            let began = std::time::Instant::now();
            let paint = pyreal_horizon::ui::dungeon_paint::paint(&floors, level, None);
            let painted = began.elapsed();
            let look = pyreal_horizon::ui::dungeon::Look {
                level,
                all_levels: false,
            };
            let began = std::time::Instant::now();
            drop(pyreal_horizon::ui::dungeon_paint::picture(
                &floors, &paint, look, None,
            ));
            let pictured = began.elapsed();
            let (x, y) = (floors.scale().1 .0 / 2, floors.scale().1 .1 / 2);
            let square = pyreal_horizon::ui::dungeon_paint::Square {
                ppm: 48,
                col: x * 8 / 1024,
                row: y * 8 / 1024,
            };
            let began = std::time::Instant::now();
            drop(pyreal_horizon::ui::dungeon_paint::close(
                &floors, &paint, look, None, square,
            ));
            println!(
                "{id} level {level}: a close square in {:?}",
                began.elapsed()
            );
            for _ in 0..60 {
                let d = &mut h.ui.windows.dungeon;
                d.sight.level = Some(level);
                d.sight.centre = Some(((w + e) / 2.0, (s + n) / 2.0));
                d.sight.zoom = 1.0;
                h.frame(&state);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            println!(
                "{id} level {level}: read {read:?}, painted in {painted:?}, pictured in {pictured:?}, {:?} at {:.2} pixels a \
                 metre, levels {}, rooms {}",
                floors.scale().1,
                floors.scale().0,
                floors.levels.len(),
                (0..floors.levels.len()).map(|l| floors.rooms_on(l).len()).sum::<usize>(),
            );
            h.frame(&state);
            let window =
                h.ui.windows
                    .rects(1.0)
                    .into_iter()
                    .find(|(id, _)| *id == WindowId::Map)
                    .map(|(_, r)| r);
            write_part(
                &dir.join(format!(
                    "dungeon-{id}-{level}{}.png",
                    if walk.is_empty() { "" } else { "-fog" }
                )),
                &h,
                &art,
                window,
            );
        }
        let end = if walk.is_empty() { "" } else { "-fog" };
        let settle = |h: &mut Harness, state: &GameState, name: &str, window: WindowId| {
            for i in 0..3000 {
                h.frame(state);
                if i > 60 && !h.ui.windows.dungeon.at_work() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let part =
                h.ui.windows
                    .rects(1.0)
                    .into_iter()
                    .find(|(id, _)| *id == window)
                    .map(|(_, r)| r);
            write_part(
                &dir.join(format!("dungeon-{id}-{name}{end}.png")),
                h,
                &art,
                part,
            );
        };
        // The legend open with portals sent beside the player, then zoomed in close, then the
        // Dungeon Atlas.
        let sent = |name: &str, n: u32, dx: f32| pyreal_horizon::ui::game::Blip {
            id: pyreal_primitives::ObjectId(n),
            dx,
            dy: 2.0,
            kind: pyreal_horizon::ui::game::BlipKind::Portal,
            colour: 0,
            shape: 0,
            name: name.into(),
        };
        let mut sent_state = GameState {
            targets: vec![
                sent("Drift Network", 1, 0.0),
                sent("Abandoned Mine", 2, 1.0),
                sent("Portal to Town Network", 3, 2.0),
            ],
            server_id: env("PYREAL_DUNGEON_SERVER"),
            ..state.clone()
        };
        let standing = h.ui.windows.dungeon.level_of_player(state.cell, 0.0);
        let d = &mut h.ui.windows.dungeon;
        d.sight = Default::default();
        d.sight.level = Some(standing);
        d.shows.legend = true;
        settle(&mut h, &sent_state, "legend", WindowId::Map);
        let d = &mut h.ui.windows.dungeon;
        d.shows.legend = false;
        d.sight.zoom = 8.0;
        settle(&mut h, &sent_state, "near", WindowId::Map);
        h.ui.windows.dungeon.sight.zoom = 3.0;
        settle(&mut h, &sent_state, "nearer", WindowId::Map);
        h.ui.windows.dungeon.shows.rotate = true;
        sent_state.heading = 30.0;
        settle(&mut h, &sent_state, "turned", WindowId::Map);
        h.ui.windows.dungeon.shows.rotate = false;
        h.ui.windows.close(WindowId::Map);
        h.ui.windows.open(WindowId::DungeonAtlas, 0.0);
        settle(&mut h, &sent_state, "atlas-here", WindowId::DungeonAtlas);
        sent_state.in_dungeon = false;
        sent_state.targets.clear();
        h.ui.windows.dungeon_atlas.look_for("dungeon of");
        h.ui.windows.dungeon_atlas.picked = Some(block);
        settle(&mut h, &sent_state, "atlas", WindowId::DungeonAtlas);
        h.ui.windows.close(WindowId::DungeonAtlas);
        // The other maps, from where the player stands.
        h.ui.windows.dungeon.sight = Default::default();
        h.ui.windows
            .navigation
            .set_view(pyreal_horizon::ui::panels::navigation::NavView {
                in_world: true,
                ..Default::default()
            });
        let radar = pyreal_horizon::draw::Rect::new(h.screen.0 - 280.0, 20.0, 270.0, 280.0);
        for (name, window) in [
            ("radar", None),
            ("rynthsuite", Some(WindowId::DungeonMap)),
            ("navigation", Some(WindowId::Navigation)),
        ] {
            h.ui.windows.close(WindowId::DungeonMap);
            if let Some(window) = window {
                h.ui.windows.open(window, 0.0);
            }
            for _ in 0..60 {
                h.frame(&state);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let part = window.map_or(Some(radar), |w| {
                h.ui.windows
                    .rects(1.0)
                    .into_iter()
                    .find(|(id, _)| *id == w)
                    .map(|(_, r)| r)
            });
            let end = if walk.is_empty() { "" } else { "-fog" };
            let file = format!("dungeon-{id}-{name}{end}.png");
            write_part(&dir.join(file), &h, &art, part);
        }
    }
}

/// Not a claim: what a frame takes with each dungeon map open in the dungeons `PYREAL_DUNGEONS`
/// names (`01F8:0100`, by commas), still, zooming, dragged, turned and with a mark pointed at, from
/// the data files `PYREAL_MAP_DATS` names, at the interface scale `PYREAL_UI_SCALE`. Spoilers on, or
/// off with half the rooms walked. In milliseconds: the middle frame, the one in twenty and the
/// longest, and the pieces drawn.
#[test]
#[ignore = "an instrument: set PYREAL_MAP_DATS and PYREAL_DUNGEONS"]
fn time_the_dungeon_maps() {
    use pyreal_horizon::art::AcArt as _;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dats), Some(list)) = (env("PYREAL_MAP_DATS"), env("PYREAL_DUNGEONS")) else {
        return;
    };
    let scale = env("PYREAL_UI_SCALE").and_then(|s| s.parse().ok());
    let store = Arc::new(
        pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open"),
    );
    for (one, spoilers) in list.split(',').flat_map(|d| [(d, true), (d, false)]) {
        let (block, start) = one.split_once(':').expect("a landblock and a cell");
        let hex = |s: &str| u16::from_str_radix(s, 16).expect("four hex digits");
        let (block, start) = (hex(block), hex(start));
        let art = Arc::new(Art::new(Arc::new(
            pyreal_horizon::pieces::Pieces::built_in(),
        )));
        art.set_ac_store(Arc::clone(&store));
        let options = pyreal_horizon::options::HorizonOptions {
            scale: Some(scale.unwrap_or(1.0)),
            rynthsuite: true,
            awareness: pyreal_horizon::ui::awareness::Settings {
                spoilers,
                mini_map: pyreal_horizon::ui::awareness::MiniMap::Dungeons,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), options),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (3456.0, 2160.0),
        };
        let mut state = GameState {
            in_world: true,
            name: "Tester".into(),
            address: "test:1".into(),
            in_dungeon: true,
            cell: Some(u32::from(block) << 16 | u32::from(start)),
            local: Some((0.0, 0.0, 0.0)),
            ..GameState::default()
        };
        while h.ui.windows.dungeon.floors.is_none() {
            h.frame(&state);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let floors = h.ui.windows.dungeon.floors.clone().expect("its rooms");
        let you = floors.spot_in(start).expect("a floor");
        // Half the rooms walked, and eighty creatures about.
        let rooms: Vec<u16> = (0..floors.levels.len())
            .flat_map(|l| floors.rooms_on(l))
            .collect();
        for room in rooms.iter().step_by(2).chain([&start]) {
            state.cell = Some(u32::from(block) << 16 | u32::from(*room));
            h.frame(&state);
        }
        state.local = Some((you.0, you.1, you.2 + 0.5));
        state.targets = rooms
            .iter()
            .filter_map(|r| floors.spot_in(*r))
            .step_by((rooms.len() / 80).max(1))
            .zip(1u32..)
            .map(|(at, n)| pyreal_horizon::ui::game::Blip {
                id: pyreal_primitives::ObjectId(n),
                dx: at.0 - you.0,
                dy: at.1 - you.1,
                kind: pyreal_horizon::ui::game::BlipKind::Creature,
                colour: 0,
                shape: 0,
                name: format!("Drudge {n}"),
            })
            .collect();
        println!("{one} {} rooms, spoilers {spoilers}", rooms.len());
        let mut present = pyreal_client_runtime::present::NullPresentation::new(3456, 2160);
        let mut overlay = pyreal_horizon::draw::Overlay::default();
        let mut time = |h: &mut Harness,
                        state: &mut GameState,
                        what: &str,
                        step: &dyn Fn(usize, &mut Harness, &mut GameState)| {
            for _ in 0..40 {
                h.frame(state);
                overlay.compose(&mut present, &art, &h.list, false, &[]);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let mut copied = 0.0f64;
            let mut took: Vec<f64> = (0..240)
                .map(|i| {
                    step(i, h, state);
                    let began = std::time::Instant::now();
                    h.frame(state);
                    let laid = began.elapsed().as_secs_f64() * 1000.0;
                    overlay.compose(&mut present, &art, &h.list, false, &[]);
                    let all = began.elapsed().as_secs_f64() * 1000.0;
                    copied = copied.max(all - laid);
                    all
                })
                .collect();
            took.sort_by(f64::total_cmp);
            let long = took.iter().filter(|t| **t > 8.0).count();
            println!(
                "  {what:34} {:6.2} {:6.2} {:6.2}  {long} over 8 ms, {copied:.2} composing, {} pieces",
                took[120],
                took[228],
                took[239],
                h.list.quads.len()
            );
        };
        // A trackpad's: a small turn, then two frames without one, in for a second and out again.
        let scroll: &dyn Fn(usize, &mut Harness, &mut GameState) = &|i, h, _| {
            if i % 3 == 0 {
                h.input.wheel = if i / 60 % 2 == 0 { 0.4 } else { -0.4 };
            }
        };
        let still: &dyn Fn(usize, &mut Harness, &mut GameState) = &|_, _, _| {};
        time(&mut h, &mut state, "no map", still);
        for id in [WindowId::Map, WindowId::DungeonMap, WindowId::DungeonAtlas] {
            h.ui.windows.open(id, 0.0);
            h.frame(&state);
            h.frame(&state);
            let r =
                h.ui.windows
                    .rects(1.0)
                    .into_iter()
                    .find(|(w, _)| *w == id)
                    .expect("the window")
                    .1;
            let middle = (r.x + r.w * 0.65, r.y + r.h * 0.55);
            let name = |what: &str| format!("{id:?} {what}");
            h.move_to(5.0, 5.0);
            time(&mut h, &mut state, &name("still"), still);
            h.move_to(middle.0, middle.1);
            let zoom: &dyn Fn(usize, &mut Harness, &mut GameState) =
                &|i, h, _| h.input.wheel = if i / 10 % 2 == 0 { 1.0 } else { -1.0 };
            time(&mut h, &mut state, &name("zooming"), zoom);
            time(&mut h, &mut state, &name("scrolled"), scroll);
            for _ in 0..7 {
                h.input.wheel = 1.0;
                h.frame(&state);
            }
            time(&mut h, &mut state, &name("zoomed in"), still);
            let drag: &dyn Fn(usize, &mut Harness, &mut GameState) = &|i, h, _| {
                if i == 0 {
                    h.press();
                }
                let by = (i % 60) as f32;
                h.move_to(middle.0 - by * 3.0, middle.1 - by * 2.0);
            };
            time(&mut h, &mut state, &name("dragged"), drag);
            h.release();
            h.frame(&state);
            if id == WindowId::DungeonAtlas {
                h.move_to(r.x + r.w * 0.1, r.y + r.h * 0.6);
                time(&mut h, &mut state, &name("list scrolled"), &|_, h, _| {
                    h.input.wheel = -1.0;
                });
            } else {
                h.ui.windows.dungeon.shows.rotate = true;
                h.ui.windows.dungeon_window.settings.shows.rotate = true;
                h.move_to(middle.0, middle.1);
                time(&mut h, &mut state, &name("rotated, zooming"), zoom);
                time(&mut h, &mut state, &name("rotated, scrolled"), scroll);
                h.move_to(5.0, 5.0);
                time(&mut h, &mut state, &name("rotated, turning"), &|i, _, s| {
                    s.heading = i as f32 * 3.0;
                });
                h.ui.windows.dungeon.shows.rotate = false;
                h.ui.windows.dungeon_window.settings.shows.rotate = false;
                state.heading = 0.0;
            }
            h.ui.windows.close(id);
        }
        // The world's map, from outdoors.
        state.in_dungeon = false;
        state.cell = Some(0xA9B4_0019);
        state.here = Some((0.42, 0.33));
        state.targets.clear();
        h.ui.windows.open(WindowId::Map, 0.0);
        while h.ui.windows.map_view.world_map().is_none() {
            h.frame(&state);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        h.frame(&state);
        let rects = h.ui.windows.rects(1.0);
        let r = rects.iter().find(|(w, _)| *w == WindowId::Map);
        let r = r.expect("the window").1;
        h.move_to(r.x + r.w * 0.55, r.y + r.h * 0.45);
        time(&mut h, &mut state, "world map still", still);
        time(&mut h, &mut state, "world map scrolled", scroll);
    }
}

/// Not a claim: Holtburg Dungeon on the Map's Dungeon tab and under the radar, from the data files
/// `PYREAL_MAP_DATS` names, into `<PYREAL_UI_SHOTS>/dungeon-map.png` (half the rooms of its third
/// level walked through, drudges on it and the levels beside it, one above selected), the same
/// zoomed in, `dungeon-map-near.png`, and `dungeon-map-all.png` (Spoilers and Show All Levels on), and the
/// radar with Mini Map set to Outdoors and in Dungeons, `dungeon-radar.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_dungeon_map_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::awareness::{MiniMap, Settings};
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_primitives::ObjectId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
        .expect("the data files open");
    let floors = pyreal_horizon::ui::dungeon::read_floors(&store, 0x01F6, 0x0100)
        .expect("Holtburg Dungeon's rooms");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    let scale = 1.25;
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                scale: Some(scale),
                rynthsuite: true,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    h.ui.options.awareness = Settings {
        mini_map: MiniMap::Dungeons,
        ..Settings::default()
    };
    let level = floors.levels.len().saturating_sub(3);
    let rooms = floors.rooms_on(level);
    let blip = |id: u32, dx: f32, dy: f32, kind: BlipKind| Blip {
        id: ObjectId(id),
        dx,
        dy,
        kind,
        colour: 0,
        shape: 0,
        name: if kind == BlipKind::Portal {
            "Portal to Holtburg".into()
        } else {
            format!("Drudge {id}")
        },
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "test:1".into(),
        in_dungeon: true,
        radar_range: 75.0,
        heading: 40.0,
        targets: vec![
            blip(1, 8.0, 6.0, BlipKind::Creature),
            blip(2, 14.0, -4.0, BlipKind::Creature),
            blip(3, -16.0, 22.0, BlipKind::Creature),
            blip(4, 30.0, -40.0, BlipKind::Portal),
        ],
        ..GameState::default()
    };
    // Drudges in rooms of the levels above and below, and two levels down for All Levels.
    let walk: Vec<u16> = rooms.iter().copied().step_by(2).collect();
    let end = walk[walk.len() / 2];
    let me = floors.spot_in(end).unwrap_or((0.0, 0.0, 0.0));
    let mut id = 10;
    for step in [1isize, -1, -2] {
        let Some(other) = level.checked_add_signed(step) else {
            continue;
        };
        let mut near: Vec<(f32, f32, f32)> = floors
            .rooms_on(other)
            .into_iter()
            .filter_map(|r| floors.spot_in(r))
            .filter(|s| floors.level_at((s.0, s.1), s.2 + 0.3) == other)
            .collect();
        near.sort_by(|a, b| {
            let d = |s: &(f32, f32, f32)| (s.0 - me.0).powi(2) + (s.1 - me.1).powi(2);
            d(a).total_cmp(&d(b))
        });
        for spot in near.into_iter().step_by(3).take(2) {
            id += 1;
            let mut b = blip(id, spot.0 - me.0, spot.1 - me.1, BlipKind::Creature);
            state.heights.insert(b.id, spot.2 - (me.2 + 0.5));
            b.name = format!("Drudge {id}");
            state.targets.push(b);
        }
    }
    // The first one above is the selection, drawn whole.
    state.target = Some(pyreal_horizon::ui::game::Target {
        id: ObjectId(11),
        ..Default::default()
    });
    state.blips.clone_from(&state.targets);
    // Walk through every other room of the level, ending in the middle one.
    for room in walk.iter().copied().chain([end]) {
        let (x, y, z) = floors.spot_in(room).unwrap_or((0.0, 0.0, 0.0));
        state.cell = Some(0x01F6_0000 | u32::from(room));
        state.local = Some((x, y, z + 0.5));
        h.frame(&state);
    }
    let start = std::time::Instant::now();
    while h.ui.windows.dungeon.floors.is_none() && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.ui.windows.open(WindowId::Map, 0.0);
    for _ in 0..30 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let map = |h: &Harness| {
        h.ui.windows
            .rects(scale)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Map)
            .map(|(_, r)| r)
    };
    write_part(&dir.join("dungeon-map.png"), &h, &art, map(&h));
    write_part(
        &dir.join("dungeon-radar.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(1640.0, 20.0, 270.0, 280.0)),
    );
    h.ui.windows.dungeon.sight.zoom = 3.0;
    for _ in 0..5 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    write_part(&dir.join("dungeon-map-near.png"), &h, &art, map(&h));
    h.ui.windows.dungeon.sight.zoom = 1.0;
    h.ui.windows.dungeon.spoilers = true;
    h.ui.windows.dungeon.shows.all_levels = true;
    for _ in 0..5 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    write_part(&dir.join("dungeon-map-all.png"), &h, &art, map(&h));
    // A route through the rooms walked, with a recall, and a wait on the level above.
    {
        use pyreal_horizon::ui::panels::navigation::{MapSpot, NavKind, NavPointView, NavView};
        let at = |(x, y, z): (f32, f32, f32)| {
            MapSpot::of(
                192.0 + f64::from(x),
                246.0 * 192.0 + f64::from(y),
                f64::from(z),
            )
        };
        let mut points: Vec<NavPointView> = walk
            .iter()
            .take(6)
            .enumerate()
            .filter_map(|(i, room)| {
                let spot = floors.spot_in(*room)?;
                Some(NavPointView {
                    id: 20 + i as u64,
                    kind: if i == 3 {
                        NavKind::Recall
                    } else {
                        NavKind::Point
                    },
                    label: "Waypoint".into(),
                    spot: Some(at(spot)),
                    ..NavPointView::default()
                })
            })
            .collect();
        if let Some(spot) = floors
            .rooms_on(level + 1)
            .first()
            .and_then(|r| floors.spot_in(*r))
        {
            points.push(NavPointView {
                id: 40,
                kind: NavKind::Pause,
                label: "Wait".into(),
                spot: Some(at(spot)),
                ..NavPointView::default()
            });
        }
        h.ui.windows.navigation.set_view(NavView {
            in_world: true,
            name: "Holtburg".into(),
            hunts: true,
            next: Some(1),
            points,
            ..NavView::default()
        });
    }
    h.ui.windows.dungeon.spoilers = false;
    h.ui.windows.dungeon.shows.all_levels = false;
    h.ui.windows.dungeon.sight.zoom = 2.0;
    for _ in 0..5 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    write_part(&dir.join("dungeon-map-route.png"), &h, &art, map(&h));
    h.ui.windows.dungeon.shows.rotate = true;
    for _ in 0..5 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    write_part(&dir.join("dungeon-map-turned.png"), &h, &art, map(&h));
}

/// Not a claim: the player's corpse in Holtburg Dungeon on the Map's Dungeon tab and the Dungeon
/// Map, from the data files `PYREAL_MAP_DATS` names, into
/// `<PYREAL_UI_SHOTS>/dungeon-corpse-{below,in-view}-{map,window}.png`: lying a level below out of
/// sight, then in sight on the player's level, the pointer on it in the Dungeon Map.
/// `PYREAL_UI_SCALE` sets the interface scale (default 1.25).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_player_s_corpse_on_the_dungeon_maps_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_horizon::ui::panels::map::spot_in;
    use pyreal_primitives::ObjectId;
    const BLOCK: u32 = 0x01F6_0000;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let store = Arc::new(
        pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open"),
    );
    let floors = pyreal_horizon::ui::dungeon::read_floors(&store, 0x01F6, 0x0100)
        .expect("Holtburg Dungeon's rooms");
    let scale: f32 = env("PYREAL_UI_SCALE")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.25);
    // The rooms of a level, each with a spot on its floor that is of that level.
    let on = |l: usize| -> Vec<(u16, (f32, f32, f32))> {
        floors
            .rooms_on(l)
            .into_iter()
            .filter_map(|r| floors.spot_in(r).map(|s| (r, s)))
            .filter(|(_, s)| floors.level_at((s.0, s.1), s.2 + 0.3) == l)
            .collect()
    };
    let level = 1;
    let (me_room, me) = on(level)[0];
    let apart = |s: &(f32, f32, f32), from: f32, to: f32| {
        let d = pyreal_primitives::num::math::hypotf(s.0 - me.0, s.1 - me.1);
        (from..=to).contains(&d)
    };
    let below = on(level - 1)
        .into_iter()
        .find(|(_, s)| apart(s, 25.0, 70.0))
        .expect("a room a level down");
    let beside = on(level)
        .into_iter()
        .find(|(_, s)| apart(s, 12.0, 40.0))
        .expect("a room on the player's level");
    for (name, (room, at), in_view) in [("below", below, false), ("in-view", beside, true)] {
        for window in [WindowId::Map, WindowId::DungeonMap] {
            let art = Arc::new(Art::new(Arc::new(
                pyreal_horizon::pieces::Pieces::built_in(),
            )));
            art.set_ac_store(Arc::clone(&store));
            let mut h = Harness {
                ui: HorizonUi::new(
                    Arc::clone(&art),
                    pyreal_horizon::options::HorizonOptions {
                        scale: Some(scale),
                        rynthsuite: true,
                        ..Default::default()
                    },
                ),
                list: DrawList::default(),
                input: InputFrame::default(),
                screen: (1920.0, 1080.0),
            };
            let cell = BLOCK | u32::from(me_room);
            let mut state = GameState {
                in_world: true,
                name: "Tester".into(),
                address: "test:1".into(),
                in_dungeon: true,
                radar_range: 75.0,
                cell: Some(cell),
                local: Some((me.0, me.1, me.2 + 0.5)),
                here: Some(spot_in(cell, me.0, me.1)),
                ..GameState::default()
            };
            let corpse_cell = BLOCK | u32::from(room);
            if in_view {
                let id = ObjectId(0x8000_0100);
                state.targets = vec![Blip {
                    id,
                    dx: at.0 - me.0,
                    dy: at.1 - me.1,
                    kind: BlipKind::Item,
                    colour: 0,
                    shape: 0,
                    name: "Corpse of Tester".into(),
                }];
                state.blip_bits.insert(id, 0x2000);
                state.heights.insert(id, at.2 - (me.2 + 0.5));
            }
            let (ns, ew) = spot_in(corpse_cell, at.0, at.1);
            let corpse = pyreal_horizon::ui::corpse::parse(&format!(
                "ns={ns}\new={ew}\ndungeon=1\ncell={corpse_cell:08X}\nz={}\n",
                at.2
            ))
            .expect("the corpse's lines");
            let start = std::time::Instant::now();
            while h.ui.windows.dungeon.floors.is_none() && start.elapsed().as_secs() < 60 {
                h.frame(&state);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            // Marked once logged in, which reads the character's marker anew.
            h.ui.windows.waypoints.corpse.mark(corpse, h.ui.time);
            h.ui.windows.open(window, 0.0);
            for _ in 0..30 {
                h.frame(&state);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let r =
                h.ui.windows
                    .rects(scale)
                    .into_iter()
                    .find(|(id, _)| *id == window)
                    .map(|(_, r)| r)
                    .expect("the window is open");
            let tag = if window == WindowId::Map {
                "map"
            } else {
                // The pointer on the corpse's place, over its stone where one is drawn.
                if let Some(v) = h.ui.windows.dungeon_window.view {
                    let p = v.on((at.0, at.1));
                    h.move_to(p.0, p.1 - 8.0 * scale);
                }
                for _ in 0..5 {
                    h.frame(&state);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                "window"
            };
            let part = Rect::new(r.x - 20.0, r.y - 20.0, r.w + 300.0, r.h + 40.0);
            write_part(
                &dir.join(format!("dungeon-corpse-{name}-{tag}.png")),
                &h,
                &art,
                Some(part),
            );
        }
    }
}

/// Not a claim: the Journal's Sense tab with four names, three of them on, and what they found, into
/// `<PYREAL_UI_SHOTS>/sense.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_sense_window_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let thing = |id: u32, name: &str, dx: f32, dy: f32, kind| Blip {
        id: ObjectId(id),
        dx,
        dy,
        kind,
        colour: 0,
        shape: 0,
        name: name.into(),
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        radar_range: 75.0,
        heading: 30.0,
        targets: vec![
            thing(1, "Olthoi Soldier", 10.0, 47.0, BlipKind::Creature),
            thing(2, "Olthoi Soldier", -60.0, 75.0, BlipKind::Creature),
            thing(3, "Gold Golem", 120.0, -100.0, BlipKind::Creature),
            thing(4, "Olthoi Soldier", -200.0, -40.0, BlipKind::Creature),
            thing(5, "Portal to Mount Esper", 30.0, 20.0, BlipKind::Portal),
            thing(6, "Drudge", 5.0, 5.0, BlipKind::Creature),
        ],
        ..GameState::default()
    };
    let mut h = Harness::with_built_in_art();
    let art = Arc::clone(&h.ui.art);
    h.frame(&state);
    for name in ["Olthoi Soldier", "Gold Golem", "Portal to", "Doomshark"] {
        h.ui.windows.sense.add(name);
    }
    h.ui.windows.sense.names[2].1 = false;
    h.ui.windows.toggle_sense(0.0);
    for _ in 0..30 {
        h.frame(&state);
    }
    let window =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::Journal)
            .map(|(_, r)| r);
    write_part(&dir.join("sense.png"), &h, &art, window);
}

/// Not a claim: the Meta window's Source view, its text in One Dark, in Pyreal's own color scheme
/// and a blue one, into `<PYREAL_UI_SHOTS>/meta-source-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_meta_source_view_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::automation::{MetaEditView, MetasView};
    use pyreal_horizon::ui::scheme::ColourScheme;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let source = "~~ Turns in at the camp, then goes back to the hunt.\n\
        STATE: {Default}\n\
        \tIF:\tAny\n\
        \t\t\tMainSlotsLE 5\n\
        \t\t\tItemCountLE 10 {Healing Kit}\n\
        \t\tDO:\tAll\n\
        \t\t\t\tChat {/f Heading back to town}\n\
        \t\t\t\tSetState {Bank}\n\
        \tIF:\tSecsInStateGE 600\n\
        \t\tDO:\tCallState {Check} {Default}\n\
        \n\
        STATE: {Bank}\n\
        \tIF:\tAlways\n\
        \t\tDO:\tEmbedNav nav1 {To the bank}\n";
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    for (scheme, file) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::EmpyreanBlue, "blue"),
    ] {
        let art = Arc::new(
            Art::new(Arc::new(pyreal_horizon::pieces::Pieces::built_in()))
                .with_scheme(scheme.scheme()),
        );
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                pyreal_horizon::options::HorizonOptions {
                    colour_scheme: scheme,
                    ..Default::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.automation.view.metas = Some(MetasView {
            on: true,
            edit: Some(MetaEditView {
                source_text: source.into(),
                ..MetaEditView::default()
            }),
            ..MetasView::default()
        });
        h.frame(&state);
        h.ui.windows.open_by_name("meta");
        for _ in 0..30 {
            h.frame(&state);
        }
        let (_, r) =
            h.ui.windows
                .meta_controls
                .iter()
                .find(|(n, _)| n == "mode source")
                .cloned()
                .expect("the Source button");
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        for _ in 0..5 {
            h.frame(&state);
        }
        let window =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(id, _)| *id == WindowId::Meta)
                .map(|(_, r)| r);
        write_part(
            &dir.join(format!("meta-source-{file}.png")),
            &h,
            &art,
            window,
        );
    }
}

/// Not a claim: RynthLua's window, each of its tabs, its list, its question and its smallest size,
/// into `<PYREAL_UI_SHOTS>/lua-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_lua_window_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::lua_window::{LuaConsole, LuaQuestion};
    use pyreal_horizon::ui::panels::WindowId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = panes::common::in_world();
    let abilities = pyreal_lua_abilities();
    for shot in [
        "scripts", "error", "auto", "editor", "suggest", "ask", "small", "corner",
    ] {
        let mut h = Harness::with_built_in_art();
        let art = Arc::clone(&h.ui.art);
        let mut view = panes::lua::view();
        view.abilities.clone_from(&abilities);
        h.ui.windows.lua.view = view;
        h.frame(&state);
        h.ui.windows.open_by_name("lua");
        if shot == "small" {
            h.ui.windows.rynthai.state.prefs.lua = Some((380, 360));
        }
        for _ in 0..30 {
            h.frame(&state);
        }
        let click = |h: &mut Harness, name: &str| {
            let of = &h.ui.windows.lua.controls;
            let r = of.iter().find(|(n, _)| n == name).expect(name).1;
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            h.frame(&state);
            h.press();
            h.frame(&state);
            h.release();
            h.frame(&state);
        };
        let lines: &[&str] = if shot == "error" {
            &[
                "--- running portal-log ---",
                "1  Holtburg",
                "error: portal-log:5: attempt to index nil with number",
                "--- finished ---",
            ]
        } else {
            &[
                "--- running Example - Tells ---",
                "Listening for tells. Press Stop to end.",
                "14:02  Someone tells you, \"group is at the crossroads\"",
                "14:05  Someone tells you, \"two spots left\"",
            ]
        };
        let name = if shot == "error" {
            "portal-log"
        } else {
            "Example - Tells"
        };
        click(&mut h, &format!("script {name}"));
        let console = LuaConsole {
            name: name.into(),
            seq: 1,
            lines: lines.iter().map(|l| (*l).to_owned()).collect(),
        };
        h.ui.windows.lua.view.console = Some(Arc::new(console));
        match shot {
            "auto" => click(&mut h, "auto portal-log"),
            "editor" | "suggest" => {
                click(&mut h, "script portal-log");
                click(&mut h, "open");
                let text = "local seen = {}\n\n-- Writes down each portal as you use it.\n\
                    on(\"portal\", function(dest)\n  seen[#seen + 1] = dest\n  \
                    print(#seen .. \"  \" .. dest)\nend)\n\nwhile true do\n  sleep(60000)\n  \
                    print(#seen .. \" portals so far\", me.health > 0.5)\nend\n";
                h.ui.windows.lua.loaded("portal-log", Some(text.into()));
                h.frame(&state);
                if shot == "suggest" {
                    h.input.chars = "local who = game.C".chars().collect();
                    h.frame(&state);
                }
            }
            "ask" => {
                h.ui.windows.lua.view.question = Some(LuaQuestion {
                    name: "portal-log".into(),
                    ..LuaQuestion::default()
                });
            }
            _ => {}
        }
        for _ in 0..5 {
            h.frame(&state);
        }
        let window = h.ui.windows.rects(1.0);
        let window = window
            .into_iter()
            .find(|(id, _)| *id == WindowId::Lua)
            .map(|(_, r)| r);
        if let Some(r) = window.filter(|_| shot == "corner") {
            h.move_to(r.right() - 6.0, r.bottom() - 6.0);
            h.frame(&state);
        }
        write_part(&dir.join(format!("lua-{shot}.png")), &h, &art, window);
    }
}

/// Not a claim: a script window's strip, and the dashboard's tab of the scripts' windows, into
/// `<PYREAL_UI_SHOTS>/script-strip.png` and `script-tab.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_scripts_windows_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::lua_window::ScriptWindow;
    use pyreal_horizon::ui::panels::WindowId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = panes::common::in_world();
    let mut h = Harness::with_built_in_art();
    let art = Arc::clone(&h.ui.art);
    let window = |script: &str, id, name: &str, shown| ScriptWindow {
        script: script.into(),
        id,
        name: name.into(),
        shown,
        error: None,
    };
    h.ui.windows.lua.windows = vec![
        window("hud-demo", 1, "Tracker demo", false),
        window("xp-tracker", 1, "XP Tracker", true),
    ];
    h.frame(&state);
    h.ui.windows.open_by_name("rynthai");
    for _ in 0..30 {
        h.frame(&state);
    }
    let of = &h.ui.windows.rynthai.state.controls;
    let r = of
        .iter()
        .find(|(n, _)| n == "tab scripts")
        .expect("the tab")
        .1;
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(2.0, 2.0);
    for _ in 0..40 {
        h.frame(&state);
    }
    let whole = h.ui.windows.rects(1.0).into_iter();
    let whole = whole
        .filter(|(id, _)| *id == WindowId::RynthAi)
        .map(|(_, r)| r)
        .next();
    write_part(&dir.join("script-tab.png"), &h, &art, whole);
    h.ui.windows.lua.strips = vec![panes::lua::strip()];
    h.frame(&state);
    h.list = std::mem::take(&mut h.ui.windows.lua.strip_lists).remove(0);
    let r = panes::lua::strip().rect;
    let around = pyreal_horizon::draw::Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0);
    write_part(&dir.join("script-strip.png"), &h, &art, Some(around));
}

/// What a script may be let do, in the host's words.
fn pyreal_lua_abilities() -> Vec<(&'static str, &'static str)> {
    vec![
        ("act", "Act for you: move, fight, cast and use items"),
        ("talk", "Talk to other players"),
        ("items", "Give, drop, salvage, sell, buy or trade items"),
        ("social", "Change your house, allegiance or fellowship"),
        ("logout", "Log out"),
    ]
}

/// Not a claim: Sense's marks over the world, a soldier ringed in view, a golem to the right and
/// a portal behind on the left pointed out by arrows, into `<PYREAL_UI_SHOTS>/sense-marks.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_sense_marks_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_horizon::ui::sense::{Marked, Spot};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let thing = |id: u32, name: &str, dx: f32, dy: f32, kind| Blip {
        id: ObjectId(id),
        dx,
        dy,
        kind,
        colour: 0,
        shape: 0,
        name: name.into(),
    };
    let placed = |id: u32, spot| Marked {
        id: ObjectId(id),
        spot: Some(spot),
        look: None,
        icon: None,
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        radar_range: 75.0,
        targets: vec![
            thing(1, "Olthoi Soldier", 4.0, 30.0, BlipKind::Creature),
            thing(2, "Gold Golem", 60.0, 10.0, BlipKind::Creature),
            thing(3, "Portal to Mount Esper", -40.0, -70.0, BlipKind::Portal),
            thing(4, "Olthoi Soldier", 0.0, 140.0, BlipKind::Creature),
        ],
        sense_marked: vec![
            placed(1, Spot::At(1010.0, 560.0)),
            placed(2, Spot::Off(80.0)),
            placed(3, Spot::Off(270.0)),
        ],
        ..GameState::default()
    };
    let mut h = Harness::with_built_in_art();
    let art = Arc::clone(&h.ui.art);
    h.frame(&state);
    for name in ["Olthoi Soldier", "Gold Golem", "Portal to"] {
        h.ui.windows.sense.add(name);
    }
    for _ in 0..30 {
        h.frame(&state);
    }
    write(&dir.join("sense-marks.png"), &h, &art);
}

/// Not a claim: the same game screen (the inventory, the log with a few lines, the vitals and a
/// question) in each colour scheme, into `<PYREAL_UI_SHOTS>/scheme-<word>.png`, then the
/// character and options windows alone, into `scheme-<word>-character.png` and
/// `scheme-<word>-options.png`. `PYREAL_UI_SCHEMES` (a comma list of words) draws only those.
/// `PYREAL_UI_HUD_DATS` (a data folder) draws the items' icons from the spells' scrolls.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_each_colour_scheme_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::{ChatLine, Item, Modifiers, Prompt, Skill, StatRow, Vital};
    use pyreal_horizon::ui::scheme::ColourScheme;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut icons: Vec<(String, u32)> = Vec::new();
    if let Some(dats) = std::env::var_os("PYREAL_UI_HUD_DATS") {
        use pyreal_assets::Decode as _;
        use pyreal_horizon::art::AcArt as _;
        use pyreal_primitives::AssetSource as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        let id = pyreal_primitives::DataId(0x0E00_000E);
        let table = pyreal_assets::tables::SpellTable::decode_payload(
            id,
            &store.read(id).expect("the spell table"),
        )
        .expect("the spell table decodes");
        for name in [
            "Flame Bolt I",
            "Heal Self I",
            "Frost Bolt I",
            "Strength Self I",
            "Lightning Bolt I",
            "Revitalize Self I",
            "Acid Stream I",
            "Imperil Other I",
            "Shock Wave I",
            "Blade Blast I",
            "Invulnerability Self I",
            "Mana Boost Self I",
        ] {
            if let Some((_, b)) = table.spells.iter().find(|(_, b)| b.name == name) {
                icons.push((format!("Scroll of {name}"), b.icon));
            }
        }
        art.set_ac_store(Arc::new(store));
    }
    let vital = |current, max| Vital { current, max };
    let pack: Vec<Item> = (0..24u32)
        .map(|i| {
            let (name, icon) = icons
                .get(i as usize % icons.len().max(1))
                .cloned()
                .unwrap_or_else(|| (format!("Thing {i}"), 0));
            Item {
                id: ObjectId(0x8000_0400 + i),
                name,
                ac_icon: (icon != 0).then_some(icon),
                stack: Some(1 + i % 3),
                ..Item::default()
            }
        })
        .collect();
    let line = |chat_type, text: &str| ChatLine {
        chat_type,
        text: text.into(),
        window: 0,
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        level: 60,
        total_xp: 1_234_567,
        xp_this: Some(40_000),
        xp_next: Some(100_000),
        health: vital(287, 350),
        stamina: vital(410, 410),
        mana: vital(125, 300),
        pyreals: 48_210,
        burden: Some(0.62),
        player_id: Some(ObjectId(1)),
        main_pack: Some(Item {
            id: ObjectId(1),
            name: "Tester".into(),
            container: true,
            ..Item::default()
        }),
        pack,
        prompts: vec![Prompt {
            id: 1,
            text: "Aldren has invited you to join the fellowship The Wanderers. Do you accept?"
                .into(),
            question: true,
            modal: false,
            waiting: 0,
            offer: None,
        }],
        ..GameState::default()
    };
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    let lines = vec![
        line(5, "Welcome to Asheron's Call!"),
        line(2, "<Tell:IIDString:1342177283:Borin>Borin<\\Tell> says, \"Anyone heading to the Shoushi drudges?\""),
        line(19, "[Fellowship] <Tell:IIDString:1342177284:Mira>Mira<\\Tell> says, \"Healing up, one sec\""),
        line(21, "You hit the drudge prowler for 12 points of slashing damage!"),
        line(3, "<Tell:IIDString:1342177282:Alba>Alba<\\Tell> tells you, \"Yes, 40k each. Where are you?\""),
        line(4, "You tell Kaelis, \"On my way to Holtburg\""),
    ];
    let stat = |name: &str, wire, vital, shown: &str, base, now| StatRow {
        name: name.into(),
        wire,
        vital,
        shown: shown.into(),
        modifiers: Modifiers::of(base, now, 0),
        cost: 12_000,
        cost_10: 130_000,
        count_10: 10,
    };
    state.stats = vec![
        stat("Strength", 1, false, "110", 100, 110),
        stat("Endurance", 2, false, "100", 100, 100),
        stat("Coordination", 4, false, "90", 100, 90),
        stat("Health", 1, true, "287 / 350", 340, 350),
        stat("Stamina", 3, true, "410 / 410", 400, 410),
        stat("Mana", 5, true, "125 / 300", 300, 300),
    ];
    let skill = |id, name: &str, value: i32, training| Skill {
        name: name.into(),
        value: value.unsigned_abs(),
        modifiers: Modifiers::of(value, value, 0),
        training,
        id,
        ..Skill::default()
    };
    state.skills = vec![
        skill(6, "Melee Defense", 235, 3),
        skill(15, "Magic Defense", 180, 2),
        skill(21, "Healing", 120, 2),
        skill(24, "Run", 190, 2),
        skill(22, "Jump", 150, 1),
    ];
    let wanted = std::env::var("PYREAL_UI_SCHEMES").unwrap_or_default();
    for scheme in ColourScheme::ALL {
        if !wanted.is_empty() && !wanted.split(',').any(|w| w.trim() == scheme.word()) {
            continue;
        }
        let options = pyreal_horizon::options::HorizonOptions {
            colour_scheme: scheme,
            ..Default::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), options),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        state.new_chat.clone_from(&lines);
        h.frame(&state);
        state.new_chat.clear();
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &state);
        let ui_art = Arc::clone(&h.ui.art);
        write(
            &dir.join(format!("scheme-{}.png", scheme.word())),
            &h,
            &ui_art,
        );
        let alone = GameState {
            prompts: Vec::new(),
            ..state.clone()
        };
        for (id, name) in [
            (WindowId::Character, "character"),
            (WindowId::Options, "options"),
        ] {
            h.ui.windows.close(WindowId::Inventory);
            h.ui.windows.open(id, 0.0);
            settle(&mut h, &alone);
            if id == WindowId::Options {
                // The Interface tab, its Color Scheme list open.
                h.ui.windows.options_page.tab = 2;
                settle(&mut h, &alone);
                for _ in 0..100 {
                    let list = h.ui.windows.options_page.control("list");
                    let row = h.ui.windows.options_page.control("Color Scheme");
                    if let (Some(l), Some(r)) = (list, row) {
                        if r.y >= l.y && r.bottom() <= l.bottom() - 260.0 {
                            break;
                        }
                    }
                    h.ui.windows.options_page.scroll[2] += 20.0;
                    h.frame(&alone);
                }
                let r =
                    h.ui.windows
                        .options_page
                        .control("Color Scheme")
                        .expect("the Color Scheme row");
                h.move_to(r.x + 10.0, r.y + r.h / 2.0);
                h.press();
                h.frame(&alone);
                h.release();
                h.frame(&alone);
                h.move_to(r.x + 20.0, r.bottom() + 3.0 * 30.0);
                settle(&mut h, &alone);
            }
            let r =
                h.ui.windows
                    .rects(1.0)
                    .into_iter()
                    .find(|(w, _)| *w == id)
                    .map(|(_, r)| r)
                    .expect("the window is open");
            let part =
                pyreal_horizon::draw::Rect::new(r.x - 8.0, r.y - 8.0, r.w + 16.0, r.h + 16.0);
            write_part(
                &dir.join(format!("scheme-{}-{name}.png", scheme.word())),
                &h,
                &ui_art,
                Some(part),
            );
            h.ui.windows.close(id);
        }
    }
}

/// Not a claim: the chat line with an item pasted after "WTS" by an Alt-click, after three lines
/// said with a piece of armour, a ring and a stack pasted, into `<PYREAL_UI_SHOTS>/paste-item.png`
/// (the whole screen) and `paste-item-chat.png` (the log window). `PYREAL_MAP_DATS` gives the
/// items their icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_an_item_pasted_to_chat_for_a_person_to_look_at() {
    use pyreal_client_contract::chat::mainchat::ChatFocusView;
    use pyreal_client_contract::view::{
        AppraisalSpellView, AppraisalView, DropTarget, MagicInfoView, SlotDecoration, WeaponView,
    };
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::appraisals::{Appraised, Status};
    use pyreal_horizon::ui::game::{ChatLine, Examined, Item};
    use pyreal_horizon::ui::input::vk;
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_horizon::ui::paste_item::Line;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let me = ObjectId(0x5000_0001);
    let item = |i: u32, name: &str, kind: u32, icon: u32, stack: u32| Item {
        id: ObjectId(0x8000_0500 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let sword = item(0, "Ivory Long Sword", t::MELEE_WEAPON, 0x0600_1355, 1);
    let gauntlets = item(1, "Chainmail Gauntlets", t::ARMOR, 0x0600_1031, 1);
    let ring = item(2, "Copper Ring", t::JEWELRY, 0x0600_10B2, 1);
    let tapers = item(3, "Prismatic Taper", t::SPELL_COMPONENTS, 0x0600_1056, 80);
    let spells = |names: &[&str]| MagicInfoView {
        spells: Some(
            names
                .iter()
                .map(|n| AppraisalSpellView {
                    resolved: true,
                    name: (*n).into(),
                    ..AppraisalSpellView::default()
                })
                .collect(),
        ),
        ..MagicInfoView::default()
    };
    let views = [
        AppraisalView {
            obj_type: t::MELEE_WEAPON,
            valid_locations: pyreal_presentation::appraisal::equip::SPEED_SHOWN,
            weapon: Some(WeaponView {
                weapon_damage: 44,
                damage_variance: 0.5,
                weapon_time: 30,
                weapon_offense: 1.05,
                ..WeaponView::default()
            }),
            workmanship: Some(7),
            ..AppraisalView::default()
        },
        AppraisalView {
            obj_type: t::ARMOR,
            valid_locations: 0x20,
            armor_level: Some(180),
            workmanship: Some(6),
            ..AppraisalView::default()
        },
        AppraisalView {
            obj_type: t::JEWELRY,
            magic: spells(&["Major Strength", "Epic Focus"]),
            ..AppraisalView::default()
        },
        AppraisalView {
            obj_type: t::SPELL_COMPONENTS,
            ..AppraisalView::default()
        },
    ];
    let items = [&sword, &gauntlets, &ring, &tapers];
    let appraised: Vec<Appraised> = items
        .iter()
        .zip(&views)
        .map(|(it, v)| {
            let v = AppraisalView {
                success: true,
                delivery: 1,
                ..v.clone()
            };
            Appraised::of(it.id, &v, Examined::default())
        })
        .collect();
    let mut focus = ChatFocusView {
        focus: 1,
        ..ChatFocusView::default()
    };
    focus.enabled[1] = true;
    focus.selectable[1] = true;
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(me),
        chat_focus: focus,
        pack: items.iter().map(|i| (*i).clone()).collect(),
        pack_capacity: Some(102),
        appraised: appraised.clone(),
        ..GameState::default()
    };
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    // The log window wide enough for the whole line.
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat.set("chat-dock-size", "680,230");
    options.chat.fix();
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    // Three lines said with an item pasted, each as Paste to Chat makes it.
    state.new_chat = items
        .iter()
        .zip(&appraised)
        .skip(1)
        .map(|(it, a)| ChatLine {
            chat_type: 2,
            text: format!("You say, \"{}\"", Line::of(it, Status::Ready(a)).fit(250)),
            window: 0,
        })
        .collect();
    h.ui.windows.open(WindowId::Inventory, 0.0);
    h.frame(&state);
    state.new_chat.clear();
    settle(&mut h, &state);
    h.input.keys.push(vk::ENTER);
    h.input
        .actions
        .push(pyreal_client_contract::actions::chat_entry::BEGIN_CHAT_MODE.0);
    h.frame(&state);
    h.input.chars = "WTS".chars().collect();
    h.frame(&state);
    let slot =
        h.ui.drops
            .iter()
            .rev()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. }))
                if *container == me)
            })
            .map(|(r, _)| *r)
            .expect("the sword's slot");
    h.move_to(slot.x + slot.w / 2.0, slot.y + slot.w / 2.0);
    h.frame(&state);
    h.input.alt = true;
    h.press();
    h.frame(&state);
    h.release();
    h.input.alt = false;
    // The pointer away, so no tooltip covers the line.
    h.move_to(1000.0, 400.0);
    state.chat_draft.clear();
    settle(&mut h, &state);
    write(&dir.join("paste-item.png"), &h, &art);
    let d = h.ui.hud.log.dock;
    let part = pyreal_horizon::draw::Rect::new(d.x - 12.0, d.y - 12.0, d.w + 24.0, d.h + 24.0);
    write_part(&dir.join("paste-item-chat.png"), &h, &art, Some(part));
}

/// Not a claim: the log window with lines that mention the player by name and by a listed word,
/// beside their own and other lines, into `<PYREAL_UI_SHOTS>/chat-highlights.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_highlighted_chat_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::ChatLine;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut options = pyreal_horizon::options::HorizonOptions::default();
    options.chat_look.also_highlight = "scarabs, Holtburg".into();
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    let line = |chat_type, text: &str| ChatLine {
        chat_type,
        text: text.into(),
        window: 0,
    };
    h.frame(&state);
    state.new_chat = vec![
        line(2, "<Tell:IIDString:1342177283:Borin>Borin<\\Tell> says, \"Anyone heading to the Shoushi drudges?\""),
        line(19, "[Fellowship] <Tell:IIDString:1342177284:Mira>Mira<\\Tell> says, \"tester, need a heal?\""),
        line(21, "You hit the drudge prowler for 12 points of slashing damage!"),
        line(3, "<Tell:IIDString:1342177282:Alba>Alba<\\Tell> tells you, \"Still buying scarabs? Meet me in Holtburg.\""),
        line(4, "You tell Alba, \"Yes, scarabs for 40k each\""),
        line(2, "<Tell:IIDString:1342177285:Ilse>Ilse<\\Tell> says, \"The protesters are at the Testers' Guild again\""),
        line(18, "[Allegiance] <Tell:IIDString:1342177286:Kael>Kael<\\Tell> says, \"Tester! Your vassal is looking for you\""),
    ];
    h.frame(&state);
    state.new_chat.clear();
    settle(&mut h, &state);
    let d = h.ui.hud.log.dock;
    let part = pyreal_horizon::draw::Rect::new(d.x - 12.0, d.y - 44.0, d.w + 24.0, d.h + 56.0);
    write_part(&dir.join("chat-highlights.png"), &h, &art, Some(part));
}

/// Not a claim: a spell bar row with spells lit, dimmed for a missing component and faded for a
/// target out of range, alone and with each reason's tooltip, into
/// `<PYREAL_UI_SHOTS>/spell-dimming*.png`. `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_spell_bar_s_dimmed_slots_for_a_person_to_look_at() {
    use pyreal_assets::Decode as _;
    use pyreal_client_contract::spellbook::SpellUnready;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::AssetSource as _;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let dats = std::env::var_os("PYREAL_MAP_DATS")
        .map(std::path::PathBuf::from)
        .expect("PYREAL_MAP_DATS names the data files");
    let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
    let id = pyreal_primitives::DataId(0x0E00_000E);
    let table = pyreal_assets::tables::SpellTable::decode_payload(
        id,
        &store.read(id).expect("the spell table"),
    )
    .expect("the spell table decodes");
    art.set_ac_store(Arc::new(store));
    let why = |n: &str| match n {
        "Frost Bolt I" => Some(SpellUnready::MissingComponent(Some("Lead Scarab".into()))),
        "Lightning Bolt I" => Some(SpellUnready::MissingComponent(Some("Hyssop".into()))),
        "Acid Stream I" | "Imperil Other I" => Some(SpellUnready::OutOfRange),
        _ => None,
    };
    let names = [
        "Flame Bolt I",
        "Frost Bolt I",
        "Acid Stream I",
        "Strength Self I",
        "Heal Self I",
        "Lightning Bolt I",
        "Imperil Other I",
        "Armor Self I",
    ];
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        ..GameState::default()
    };
    for name in names {
        let (sid, b) = table
            .spells
            .iter()
            .find(|(_, b)| b.name == name)
            .unwrap_or_else(|| panic!("{name} is in the spell table"));
        state.spells.push(pyreal_horizon::ui::game::Spell {
            charge: None,
            id: *sid,
            name: name.into(),
            school: b.school,
            level: 1,
            ac_icon: b.icon,
            icon_power: pyreal_rules::magic::scarab_power_level(
                pyreal_client_contract::spellbook::power_component(b.raw_comps[0], b.comp_key),
            ),
            bitfield: b.bitfield,
            topic: None,
        });
        if let Some(w) = why(name) {
            state.spell_unready.insert(*sid, w);
        }
    }
    state.spell_tabs = vec![state.spells.iter().map(|s| s.id).collect()];
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    settle(&mut h, &state);
    let slot = |h: &Harness, i: usize| {
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: i }))
            .map(|(r, _)| *r)
            .expect("the spell slot is on screen")
    };
    let (first, last) = (slot(&h, 0), slot(&h, names.len() - 1));
    let part = Some(pyreal_horizon::draw::Rect::new(
        first.x - 60.0,
        first.y - 20.0,
        last.right() - first.x + 300.0,
        first.h + 140.0,
    ));
    h.move_to(1.0, 1.0);
    settle(&mut h, &state);
    write_part(&dir.join("spell-dimming.png"), &h, &art, part);
    for (i, name) in [
        (1, "spell-dimming-components.png"),
        (2, "spell-dimming-range.png"),
    ] {
        let r = slot(&h, i);
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        settle(&mut h, &state);
        write_part(&dir.join(name), &h, &art, part);
    }
    // The setting off: every slot lit.
    let mut off = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                spell_dimming: false,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    off.move_to(1.0, 1.0);
    settle(&mut off, &state);
    write_part(&dir.join("spell-dimming-off.png"), &off, &art, part);
}

/// Not a claim: a Life spell with Life Magic untrained (War and Creature trained), in the spell
/// bar's tooltip, the Spellbook's details and the spell window, into
/// `<PYREAL_UI_SHOTS>/untrained-{bar,spellbook,info}.png`. `PYREAL_MAP_DATS` names the data files.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_an_untrained_school_s_spell_lines_for_a_person_to_look_at() {
    use pyreal_assets::Decode as _;
    use pyreal_client_contract::view::SpellExamineView;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::{Skill, Spell};
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::AssetSource as _;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let dats = std::env::var_os("PYREAL_MAP_DATS")
        .map(std::path::PathBuf::from)
        .expect("PYREAL_MAP_DATS names the data files");
    let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
    let id = pyreal_primitives::DataId(0x0E00_000E);
    let table = pyreal_assets::tables::SpellTable::decode_payload(
        id,
        &store.read(id).expect("the spell table"),
    )
    .expect("the spell table decodes");
    art.set_ac_store(Arc::new(store));
    let names = ["Flame Bolt I", "Strength Self I", "Heal Self I"];
    let skill = |id, training| Skill {
        id,
        name: String::new(),
        training,
        ..Skill::default()
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        skills: vec![skill(34, 2), skill(31, 2), skill(33, 1)],
        ..GameState::default()
    };
    let mut heal = None;
    for name in names {
        let (sid, b) = table
            .spells
            .iter()
            .find(|(_, b)| b.name == name)
            .unwrap_or_else(|| panic!("{name} is in the spell table"));
        let icon_power = pyreal_rules::magic::scarab_power_level(
            pyreal_client_contract::spellbook::power_component(b.raw_comps[0], b.comp_key),
        );
        state.spells.push(Spell {
            charge: None,
            id: *sid,
            name: name.into(),
            school: b.school,
            level: 1,
            ac_icon: b.icon,
            icon_power,
            bitfield: b.bitfield,
            topic: None,
        });
        heal = Some((
            *sid,
            SpellExamineView {
                name: name.into(),
                description: b.description.clone(),
                school: b.school,
                base_mana: b.base_mana,
                duration: -1.0,
                icon: Some(pyreal_primitives::DataId(b.icon)),
                level: 1,
                icon_power,
                bitfield: b.bitfield,
                ..SpellExamineView::default()
            },
        ));
    }
    let heal = heal.expect("Heal Self I");
    state.spell_tabs = vec![state.spells.iter().map(|s| s.id).collect()];
    state.spell_detail = Some(heal.clone());
    state.spell_identify = Some(heal.clone());
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    settle(&mut h, &state);
    let slot = |h: &Harness, i: usize| {
        h.ui.drops
            .iter()
            .find(|(_, d)| *d == Some(Drop::SpellSlot { tab: 0, index: i }))
            .map(|(r, _)| *r)
            .expect("the spell slot is on screen")
    };
    let first = slot(&h, 0);
    let bar_part = Some(pyreal_horizon::draw::Rect::new(
        first.x - 60.0,
        first.y - 20.0,
        460.0,
        first.h + 140.0,
    ));
    let r = slot(&h, 2);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    settle(&mut h, &state);
    write_part(&dir.join("untrained-bar.png"), &h, &art, bar_part);
    // The spell window, from a right-click on the slot.
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(&state);
    h.move_to(1.0, 1.0);
    settle(&mut h, &state);
    write(&dir.join("untrained-info.png"), &h, &art);
    // The Spellbook opens on the Life tab with the spell chosen once it is learned.
    let mut book = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let learned = state.spells.pop().expect("Heal Self I");
    book.move_to(1.0, 1.0);
    settle(&mut book, &state);
    state.spells.push(learned);
    settle(&mut book, &state);
    write(&dir.join("untrained-spellbook.png"), &book, &art);
}

/// Not a claim: the Spellbook's War tab with a spell of each level and the row of level filters,
/// levels II and V switched off, at `PYREAL_UI_SCALE` (default 1), into
/// `<PYREAL_UI_SHOTS>/spellbook-levels-<era>-<scale>.png`, and all levels on into
/// `spellbook-levels-<era>-<scale>-all.png`, and with level III off too and the pointer on it into
/// `spellbook-levels-<era>-<scale>-tip.png`. `spellbook-levels-<era>-<scale>-rects.txt` says where
/// the filters and the listed spells' icons are in them. `PYREAL_MAP_DATS` names the data files;
/// `PYREAL_UI_ERA` is `eor` (default), `2005` or `1999`, whose worlds need End of Retail's data
/// files in `PYREAL_UI_LATER_DATS`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_spellbook_level_filters_for_a_person_to_look_at() {
    use pyreal_assets::Decode as _;
    use pyreal_client_contract::spellbook::power_component;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Spell;
    use pyreal_horizon::ui::kit::BODY_TOP;
    use pyreal_primitives::AssetSource as _;
    let env = |k| std::env::var_os(k).filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let scale: f32 = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let era = std::env::var("PYREAL_UI_ERA").unwrap_or_else(|_| "eor".into());
    let profile = match era.as_str() {
        "2005" => pyreal_primitives::EraId::Infiltration,
        "1999" => pyreal_primitives::EraId::Launch,
        _ => pyreal_primitives::EraId::Eor,
    };
    let store = if pyreal_dat::holds_classic_dats(Path::new(&dats)) {
        // An older world reads its interface from the End of Retail files beside it.
        let later =
            env("PYREAL_UI_LATER_DATS").expect("PYREAL_UI_LATER_DATS names End of Retail's");
        pyreal_dat::RetailDatStore::open_classic_with_modern(Path::new(&dats), Path::new(&later))
    } else {
        pyreal_dat::RetailDatStore::open_dir(Path::new(&dats))
    }
    .expect("the data files open");
    let id = pyreal_primitives::DataId(0x0E00_000E);
    let table = pyreal_assets::tables::SpellTable::decode_payload_in(
        store.era_of(id),
        id,
        &store.read(id).expect("the spell table"),
    )
    .expect("the spell table decodes");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    // A War spell of each level, Flame Bolt where the level has one.
    let mut by_level: Vec<Option<Spell>> = vec![None; 9];
    let mut rows: Vec<_> = table.spells.iter().filter(|(_, b)| b.school == 1).collect();
    rows.sort_by_key(|(_, b)| (!b.name.contains("Flame Bolt"), b.name.clone()));
    for (sid, b) in rows {
        let icon_power =
            pyreal_rules::magic::scarab_power_level(power_component(b.raw_comps[0], b.comp_key));
        let level = pyreal_rules::magic::spell_level_by_rough_heuristic(icon_power);
        let Some(slot) = by_level
            .get_mut(level as usize)
            .filter(|s| s.is_none() && level > 0)
        else {
            continue;
        };
        *slot = Some(Spell {
            charge: None,
            id: *sid,
            name: b.name.clone(),
            school: b.school,
            level,
            ac_icon: b.icon,
            icon_power,
            bitfield: b.bitfield,
            topic: None,
        });
    }
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: pyreal_client_contract::combat_mode::NONCOMBAT,
        spells: by_level.into_iter().flatten().collect(),
        spell_tabs: vec![Vec::new()],
        ..GameState::default()
    };
    state.world_services.era_ui = pyreal_client_contract::era::EraUiFacts::for_profile(profile);
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                scale: Some(scale),
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32 * scale.max(1.0), H as f32 * scale.max(1.0)),
    };
    h.move_to(1.0, 1.0);
    h.frame(&state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    settle(&mut h, &state);
    let (x, y) =
        h.ui.windows
            .state(WindowId::Actions)
            .pos
            .expect("the spellbook was drawn");
    let ((w, wh), _) = WindowId::Actions.geometry();
    let part = Some(pyreal_horizon::draw::Rect::new(
        x - 12.0 * scale,
        y - 12.0 * scale,
        (w + 24.0) * scale,
        (wh + 48.0) * scale,
    ));
    let name = format!("spellbook-levels-{era}-{scale}");
    let levels_off = |h: &mut Harness, levels: &[u32]| {
        use pyreal_horizon::ui::panels::spell_filters::{level_bit, Off};
        let levels = levels.iter().fold(0, |m, l| m | level_bit(*l));
        h.ui.windows.spell_filters.set(0, Off { levels, own: 0 });
    };
    levels_off(&mut h, &[2, 5]);
    settle(&mut h, &state);
    write_part(&dir.join(format!("{name}.png")), &h, &art, part);
    levels_off(&mut h, &[]);
    settle(&mut h, &state);
    write_part(&dir.join(format!("{name}-all.png")), &h, &art, part);
    let body = pyreal_horizon::draw::Rect::new(
        x + 12.0 * scale,
        y + BODY_TOP * scale,
        (w - 24.0) * scale,
        (wh - BODY_TOP - 10.0) * scale,
    );
    let row = pyreal_horizon::ui::panels::spell_level_row(body, scale);
    let filters = pyreal_horizon::ui::panels::spell_filter_rects(row, scale, &[8]).remove(0);
    // Where the filters and the listed spells' icons are in the pictures, a line each:
    // `filter|spell <level> x y w h`.
    let list = pyreal_horizon::ui::panels::spell_list_rect(body, scale);
    let (ox, oy) = (x - 12.0 * scale, y - 12.0 * scale);
    let mut rects = String::new();
    for (level, r) in (1..).zip(&filters) {
        rects += &format!("filter {level} {} {} {} {}\n", r.x - ox, r.y - oy, r.w, r.h);
    }
    for (i, s) in state.spells.iter().enumerate() {
        rects += &format!(
            "spell {} {} {} {} {}\n",
            s.level,
            list.x + 4.0 * scale - ox,
            list.y + (i as f32 * 40.0 + 2.0) * scale - oy,
            34.0 * scale,
            34.0 * scale
        );
    }
    std::fs::write(dir.join(format!("{name}-rects.txt")), rects).expect("the rects' file");
    // The pointer on level III's filter, switched off.
    let iii = filters[2];
    levels_off(&mut h, &[2, 3, 5]);
    h.move_to(iii.x + iii.w / 2.0, iii.y + iii.h / 2.0);
    settle(&mut h, &state);
    write_part(&dir.join(format!("{name}-tip.png")), &h, &art, part);
}

/// Not a claim: the Spellbook's tab for each school with its level VI spells and its own filters:
/// all on into `<PYREAL_UI_SHOTS>/spellbook-<school>-<era>-<scale>.png`, and with some off and the
/// pointer on the last one into `...-off.png`. The variables are those of
/// [`draw_the_spellbook_level_filters_for_a_person_to_look_at`].
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_spellbook_school_filters_for_a_person_to_look_at() {
    use pyreal_assets::Decode as _;
    use pyreal_client_contract::spellbook::{power_component, spell_topic};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::game::Spell;
    use pyreal_horizon::ui::kit::BODY_TOP;
    use pyreal_horizon::ui::panels::{spell_filter_rects, spell_level_row};
    use pyreal_primitives::{AssetSource as _, EraId};
    let env = |k| std::env::var_os(k).filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let scale: f32 = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let era = std::env::var("PYREAL_UI_ERA").unwrap_or_else(|_| "eor".into());
    let profile = match era.as_str() {
        "2005" => EraId::Infiltration,
        "1999" => EraId::Launch,
        _ => EraId::Eor,
    };
    let store = if pyreal_dat::holds_classic_dats(Path::new(&dats)) {
        let later =
            env("PYREAL_UI_LATER_DATS").expect("PYREAL_UI_LATER_DATS names End of Retail's");
        pyreal_dat::RetailDatStore::open_classic_with_modern(Path::new(&dats), Path::new(&later))
    } else {
        pyreal_dat::RetailDatStore::open_dir(Path::new(&dats))
    }
    .expect("the data files open");
    let id = pyreal_primitives::DataId(0x0E00_000E);
    let table = pyreal_assets::tables::SpellTable::decode_payload_in(
        store.era_of(id),
        id,
        &store.read(id).expect("the spell table"),
    )
    .expect("the spell table decodes");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::new(store));
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: pyreal_client_contract::combat_mode::NONCOMBAT,
        spell_tabs: vec![Vec::new()],
        ..GameState::default()
    };
    for (sid, b) in table.spells.iter().filter(|(_, b)| b.name.ends_with(" VI")) {
        let icon_power =
            pyreal_rules::magic::scarab_power_level(power_component(b.raw_comps[0], b.comp_key));
        state.spells.push(Spell {
            charge: None,
            id: *sid,
            name: b.name.clone(),
            school: b.school,
            level: 6,
            ac_icon: b.icon,
            icon_power,
            bitfield: b.bitfield,
            topic: spell_topic(profile, b.school, b.category),
        });
    }
    state.world_services.era_ui = pyreal_client_contract::era::EraUiFacts::for_profile(profile);
    // Each tab, its groups' sizes, and what is off: the group and the icon in it.
    type Picks = &'static [(usize, usize)];
    let tabs: [(&str, &[usize], Picks); 5] = [
        ("war", &[7], &[(0, 3)]),
        ("life", &[2, 8], &[(0, 0), (1, 3), (1, 4)]),
        ("item", &[4], &[(0, 1)]),
        ("creature", &[2, 2], &[(0, 1), (1, 0)]),
        ("void", &[3], &[(0, 1)]),
    ];
    for (tab, (school, groups, picks)) in tabs.into_iter().enumerate() {
        if school == "void" && profile != EraId::Eor {
            continue;
        }
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                pyreal_horizon::options::HorizonOptions {
                    scale: Some(scale),
                    ..Default::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32 * scale.max(1.0), H as f32 * scale.max(1.0)),
        };
        h.move_to(1.0, 1.0);
        h.frame(&state);
        h.ui.windows.open(WindowId::Actions, 0.0);
        settle(&mut h, &state);
        let (x, y) =
            h.ui.windows
                .state(WindowId::Actions)
                .pos
                .expect("the spellbook was drawn");
        let ((w, wh), _) = WindowId::Actions.geometry();
        let part = Some(Rect::new(
            x - 12.0 * scale,
            y - 12.0 * scale,
            (w + 24.0) * scale,
            (wh + 48.0) * scale,
        ));
        let body = Rect::new(
            x + 12.0 * scale,
            y + BODY_TOP * scale,
            (w - 24.0) * scale,
            (wh - BODY_TOP - 10.0) * scale,
        );
        let labels = ["War", "Life", "Item", "Creature", "Void", "Components"];
        let labels: Vec<&str> = labels
            .into_iter()
            .filter(|l| *l != "Void" || profile == EraId::Eor)
            .collect();
        let mut scratch = DrawList::default();
        let heads = pyreal_horizon::ui::kit::tab_rects(
            &pyreal_horizon::ui::paint::Painter {
                list: &mut scratch,
                art: &art,
                scale,
                screen: h.screen,
                fade: 1.0,
            },
            Rect::new(body.x, body.y, body.w, 26.0 * scale),
            &labels,
        );
        let press = |h: &mut Harness, r: Rect| {
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            h.input.down[0] = true;
            h.input.pressed[0] = true;
            h.frame(&state);
            h.input.down[0] = false;
            h.input.released[0] = true;
            h.frame(&state);
        };
        press(&mut h, heads[tab]);
        h.move_to(1.0, 1.0);
        settle(&mut h, &state);
        let name = format!("spellbook-{school}-{era}-{scale}");
        write_part(&dir.join(format!("{name}.png")), &h, &art, part);
        let levels = (1..=8)
            .map(pyreal_client_contract::spellbook::level_mask)
            .filter(|bit| state.world_services.era_ui.spell_filter(*bit))
            .count();
        let groups = [&[levels], groups].concat();
        let icons = spell_filter_rects(spell_level_row(body, scale), scale, &groups);
        for (group, i) in picks {
            press(&mut h, icons[*group + 1][*i]);
        }
        settle(&mut h, &state);
        write_part(&dir.join(format!("{name}-off.png")), &h, &art, part);
    }
}

/// Tidy Pack on a messy main pack: before, with the pointer on Tidy, its menu row, part way with
/// Stop, and after, the steps laid out as the game answers them (stacks of 100 at most). Writes
/// `tidy-before.png`, `tidy-button.png`, `tidy-menu.png`, `tidy-keep.png`, `tidy-junk.png`,
/// `tidy-filter.png`, `tidy-filter-panel.png`, `tidy-during.png` and `tidy-after.png`. With
/// `PYREAL_MAP_DATS` the items carry icons from the data files.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_tidy_pack_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ItemRunKind, ItemRunProgress, ItemStep, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::panels::marks::Mark;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = env("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    // Names, kinds, icons and classes as the End of Retail world has them.
    let things: [(&str, u32, u32, u32, Option<u32>); 20] = [
        (
            "Prismatic Taper",
            t::SPELL_COMPONENTS,
            0x0600_262A,
            20631,
            Some(40),
        ),
        ("Helmet", t::ARMOR, 0x0600_0FCF, 75, None),
        ("Bread", t::FOOD, 0x0600_103F, 259, Some(3)),
        ("Black Opal", t::GEM, 0x0600_2CB3, 2402, Some(1)),
        ("Long Sword", t::MELEE_WEAPON, 0x0600_1661, 351, None),
        ("Ruby", t::GEM, 0x0600_2C9A, 2411, Some(1)),
        ("Mana Potion", t::MISC, 0x0600_32E2, 379, Some(2)),
        (
            "Lead Scarab",
            t::SPELL_COMPONENTS,
            0x0600_13E7,
            691,
            Some(4),
        ),
        (
            "Prismatic Taper",
            t::SPELL_COMPONENTS,
            0x0600_262A,
            20631,
            Some(80),
        ),
        ("Ring", t::JEWELRY, 0x0600_14F6, 297, None),
        ("Bread", t::FOOD, 0x0600_103F, 259, Some(5)),
        ("Yumi", t::MISSILE_WEAPON, 0x0600_158F, 363, None),
        ("Necklace", t::JEWELRY, 0x0600_1550, 622, None),
        ("Ruby", t::GEM, 0x0600_2C9A, 2411, Some(2)),
        ("Leather Boots", t::ARMOR, 0x0600_0FAE, 115, None),
        ("Mana Stone", t::MANASTONE, 0x0600_32D0, 2435, Some(1)),
        ("Apple", t::FOOD, 0x0600_1049, 258, Some(4)),
        ("Mana Potion", t::MISC, 0x0600_32E2, 379, Some(5)),
        (
            "Salvaged Iron",
            t::TINKERING_MATERIAL,
            0x0600_102C,
            20986,
            Some(1),
        ),
        (
            "Lead Scarab",
            t::SPELL_COMPONENTS,
            0x0600_13E7,
            691,
            Some(7),
        ),
    ];
    let pack: Vec<Item> = (0u32..)
        .zip(things)
        .map(|(i, (name, kind, icon, wcid, stack))| Item {
            id: ObjectId(0x8000_0600 + i),
            name: name.into(),
            wcid,
            ac_icon: Some(icon),
            stack,
            decoration: Some(SlotDecoration {
                obj_type: kind,
                icon_id: icon,
                stack_size: stack.unwrap_or(1),
                ..SlotDecoration::default()
            }),
            ..Item::default()
        })
        .collect();
    let me = ObjectId(0x5000_0001);
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(me),
        main_pack: Some(Item {
            id: me,
            name: "Tester".into(),
            container: true,
            ..Item::default()
        }),
        pack: pack.clone(),
        pack_capacity: Some(102),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, &state);
    // The opal and the necklace are Junk, the sword Keep, once the character's marks are read.
    h.ui.windows.marks.set(&pack[3], Some(Mark::Junk));
    h.ui.windows.marks.set(&pack[12], Some(Mark::Junk));
    h.ui.windows.marks.set(&pack[4], Some(Mark::Keep));
    settle(&mut h, &state);
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r);
    let tidy = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 34.0).abs() < 0.5)
        .min_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap())
        .expect("the Tidy button");
    let Some(pyreal_client_contract::UiRequest::ItemRun { steps, .. }) =
        h.ui.windows.tidy_request(&state, 0)
    else {
        panic!("a tidy to show");
    };
    // The steps as the game answers them: a merge pours what fits, an arrange puts its item next.
    let after = |n: usize| {
        let mut items = pack.clone();
        let mut next = 0;
        for step in &steps[..n] {
            let at = |items: &[Item], id: ObjectId| items.iter().position(|i| i.id == id);
            match *step {
                ItemStep::Merge { item, into } => {
                    let (Some(a), Some(b)) = (at(&items, item), at(&items, into)) else {
                        continue;
                    };
                    let room = 100 - items[b].stack.unwrap_or(1);
                    let amount = items[a].stack.unwrap_or(1).min(room);
                    items[b].stack = items[b].stack.map(|s| s + amount);
                    items[a].stack = items[a].stack.map(|s| s - amount);
                    for i in [a, b] {
                        let n = items[i].stack.unwrap_or(1);
                        if let Some(d) = items[i].decoration.as_mut() {
                            d.stack_size = n;
                        }
                    }
                    if items[a].stack == Some(0) {
                        items.remove(a);
                    }
                }
                ItemStep::Arrange { item, .. } => {
                    if let Some(i) = at(&items, item) {
                        let it = items.remove(i);
                        items.insert(next.min(items.len()), it);
                        next += 1;
                    }
                }
                _ => {}
            }
        }
        items
    };
    write_part(&dir.join("tidy-before.png"), &h, &art, r);
    h.move_to(tidy.x + tidy.w / 2.0, tidy.y + tidy.h / 2.0);
    settle(&mut h, &state);
    // Wide enough for the tooltip beside the pointer.
    write_part(
        &dir.join("tidy-button.png"),
        &h,
        &art,
        r.map(|r| pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 360.0, r.h)),
    );
    // The main pack's menu, a right-click on its tile, ends with Tidy Pack.
    let main =
        h.ui.drops
            .iter()
            .find(|(_, t)| {
                matches!(t, Some(pyreal_horizon::ui::kit::Drop::Target(
                pyreal_client_contract::view::DropTarget::Container(c)
            )) if *c == me)
            })
            .map(|(r, _)| *r)
            .expect("the main pack's tile");
    h.move_to(main.x + main.w / 2.0, main.y + main.h / 2.0);
    h.frame(&state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(&state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    settle(&mut h, &state);
    // The pointer on the last row, Tidy Pack.
    let menu = h.ui.windows.pad_box.expect("the pack's menu");
    h.move_to(menu.x + menu.w / 2.0, menu.bottom() - 16.0);
    settle(&mut h, &state);
    write_part(&dir.join("tidy-menu.png"), &h, &art, r);
    h.ui.windows.item_menu = None;
    // Keep, Junk and Filter with the sword selected, each with its tooltip; then the filter's
    // panel open.
    {
        let selected = GameState {
            target: Some(pyreal_horizon::ui::game::Target {
                id: pack[4].id,
                name: pack[4].name.clone(),
                ..Default::default()
            }),
            ..state.clone()
        };
        let wide = r.map(|r| pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 360.0, r.h));
        let heading: Vec<pyreal_horizon::draw::Rect> = {
            let mut v: Vec<_> = h
                .input
                .nav
                .last
                .targets
                .iter()
                .map(|t| t.rect)
                .filter(|b| (b.w - 34.0).abs() < 0.5)
                .filter(|b| b.y < tidy.bottom())
                .collect();
            v.sort_by(|a, b| a.x.total_cmp(&b.x));
            v
        };
        // Tidy, Keep, Junk and Filter, left to right.
        for (b, name) in heading
            .iter()
            .skip(1)
            .zip(["tidy-keep", "tidy-junk", "tidy-filter"])
        {
            h.move_to(b.x + b.w / 2.0, b.y + b.h / 2.0);
            settle(&mut h, &selected);
            write_part(&dir.join(format!("{name}.png")), &h, &art, wide);
        }
        h.move_to(0.0, 0.0);
        show_filter(&mut h, true);
        settle(&mut h, &selected);
        write_part(
            &dir.join("tidy-filter-panel.png"),
            &h,
            &art,
            // The panel opens on whichever side of the window has room.
            r.map(|r| {
                pyreal_horizon::draw::Rect::new(r.x - 470.0, r.y - 20.0, r.w + 940.0, r.h + 40.0)
            }),
        );
        show_filter(&mut h, false);
        settle(&mut h, &state);
    }
    let part = 9.min(steps.len());
    let during = GameState {
        pack: after(part),
        item_run: Some(ItemRunProgress {
            kind: ItemRunKind::Tidy,
            done: u32::try_from(part).unwrap(),
            total: u32::try_from(steps.len()).unwrap(),
        }),
        ..state.clone()
    };
    h.move_to(0.0, 0.0);
    settle(&mut h, &during);
    write_part(&dir.join("tidy-during.png"), &h, &art, r);
    let done = GameState {
        pack: after(steps.len()),
        ..state.clone()
    };
    settle(&mut h, &done);
    write_part(&dir.join("tidy-after.png"), &h, &art, r);
}

/// Not a claim: the stance button in the missile stance with a bow and 250 arrows, the bow with
/// none, throwing axes, the setting off and the gamepad's HUD, into
/// `<PYREAL_UI_SHOTS>/combat-ammo*.png`. `PYREAL_MAP_DATS` names the data files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_ammunition_over_the_stance_button_for_a_person_to_look_at() {
    use pyreal_client_contract::combat_mode::MISSILE;
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::{Item, Vital};
    use pyreal_primitives::ObjectId;
    use pyreal_rules::slots::loc;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    // The End of Retail Shortbow, Arrow and Throwing Axe: their icons and where they go.
    let item = |n: u32, name: &str, icon: u32, worn: u32, ammo_type: u16, stack: u32| Item {
        id: ObjectId(0x8000_0600 + n),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(stack),
        worn,
        equip_locations: worn,
        ammo_type,
        decoration: Some(SlotDecoration {
            obj_type: 0x100,
            icon_id: icon,
            stack_size: stack,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let bow = item(0, "Shortbow", 0x0600_1599, loc::MISSILE_WEAPON, 1, 1);
    let arrows = item(1, "Arrow", 0x0600_10E6, loc::MISSILE_AMMO, 1, 250);
    let axes = item(2, "Throwing Axe", 0x0600_10BD, loc::MISSILE_WEAPON, 0, 12);
    let vital = |n| Vital { current: n, max: n };
    let state = |equipped: Vec<Item>| GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: MISSILE,
        health: vital(200),
        stamina: vital(300),
        mana: vital(150),
        equipped,
        ..GameState::default()
    };
    let harness = |on: bool| Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                combat_ammo: on,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let part = Some(pyreal_horizon::draw::Rect::new(560.0, 760.0, 800.0, 320.0));
    for (equipped, on, pad, name) in [
        (
            vec![bow.clone(), arrows.clone()],
            true,
            false,
            "combat-ammo.png",
        ),
        (vec![bow.clone()], true, false, "combat-ammo-none.png"),
        (vec![axes], true, false, "combat-ammo-thrown.png"),
        (vec![bow.clone()], false, false, "combat-ammo-off.png"),
        (vec![bow, arrows], true, true, "combat-ammo-pad.png"),
    ] {
        let mut h = harness(on);
        if pad {
            h.input.pad.mode = Some(pyreal_horizon::ui::input::PadHints::Cursor);
        }
        let s = state(equipped);
        settle(&mut h, &s);
        write_part(&dir.join(name), &h, &art, part);
    }
}

/// Not a claim: the dual wield hand icons beside the power bar, both hands and main hand
/// chosen, into `<PYREAL_UI_SHOTS>/dual-wield-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_dual_wield_hands_for_a_person_to_look_at() {
    use pyreal_client_contract::combat_mode::MELEE;
    use pyreal_horizon::ui::game::Vital;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let vital = |n| Vital { current: n, max: n };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: MELEE,
        dual_wielding: true,
        health: vital(200),
        stamina: vital(300),
        mana: vital(150),
        ..GameState::default()
    };
    let part = Some(pyreal_horizon::draw::Rect::new(360.0, 760.0, 1200.0, 320.0));
    for (main_hand, name) in [
        (false, "dual-wield-both.png"),
        (true, "dual-wield-main.png"),
    ] {
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                pyreal_horizon::options::HorizonOptions {
                    dual_wield_main_hand: main_hand,
                    ..Default::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        settle(&mut h, &state);
        write_part(&dir.join(name), &h, &art, part);
    }
}

/// Not a claim: a shop's refusal arriving with the vendor and the inventory open over the
/// warnings' line, into `<PYREAL_UI_SHOTS>/warning-over-windows.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_warning_over_the_vendor_and_inventory_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ShopRow, ShopView};
    use pyreal_horizon::ui::game::{ChatLine, Item};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let row = |id: u32, name: &str| ShopRow {
        item: pyreal_primitives::ObjectId(id),
        name: name.into(),
        amount: -1,
        ..ShopRow::default()
    };
    let item = |name: &str| Item {
        name: name.into(),
        ..Item::default()
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        pack: vec![
            item("Leather Cap"),
            item("Health Potion"),
            item("Pyreal Mote"),
        ],
        shop: Some(ShopView {
            open: true,
            stock: vec![
                row(0x8000_0201, "Bread"),
                row(0x8000_0202, "Healing Kit"),
                row(0x8000_0203, "Arrow"),
            ],
            ..ShopView::default()
        }),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    for (id, x, y) in [
        (WindowId::Inventory, 760.0, 60.0),
        (WindowId::Vendor, 560.0, 90.0),
    ] {
        let mut s = h.ui.windows.state(id);
        s.pos = Some((x, y));
        h.ui.windows.set_state(id, s);
    }
    settle(&mut h, &state);
    state.new_chat = vec![ChatLine {
        chat_type: 0x1A,
        text: "That item cannot be sold here".into(),
        window: 0,
    }];
    h.frame(&state);
    state.new_chat.clear();
    settle(&mut h, &state);
    write_part(
        &dir.join("warning-over-windows.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(460.0, 0.0, 1000.0, 600.0)),
    );
}

/// Not a claim: the vendor, the inventory and the character window stacked over one another with
/// the Filter button's tooltip over them, into `<PYREAL_UI_SHOTS>/stacked-windows.png` (with
/// `PYREAL_UI_APART`, the inventory, burden and character windows side by side,
/// `apart-windows.png`); with
/// `PYREAL_UI_ALPHA` and `PYREAL_UI_LAYERS`, its layers for `engine-view --ui-layers`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_stacked_windows_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ShopRow, ShopView};
    use pyreal_horizon::ui::game::Item;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let row = |id: u32, name: &str| ShopRow {
        item: pyreal_primitives::ObjectId(id),
        name: name.into(),
        amount: -1,
        ..ShopRow::default()
    };
    let item = |name: &str| Item {
        name: name.into(),
        ..Item::default()
    };
    let apart = std::env::var_os("PYREAL_UI_APART").is_some();
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        pack: vec![
            item("Leather Cap"),
            item("Health Potion"),
            item("Pyreal Mote"),
        ],
        shop: (!apart).then(|| ShopView {
            open: true,
            stock: vec![
                row(0x8000_0201, "Bread"),
                row(0x8000_0202, "Healing Kit"),
                row(0x8000_0203, "Arrow"),
            ],
            ..ShopView::default()
        }),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.ui.windows.open(WindowId::Character, -1.0);
    h.frame(&state);
    // `PYREAL_UI_APART`: the inventory, burden and character windows side by side, none over
    // another, and no tooltip.
    let (windows, places) = if apart {
        (
            [WindowId::Inventory, WindowId::Burden, WindowId::Character],
            [(40.0, 60.0), (620.0, 60.0), (1100.0, 60.0)],
        )
    } else {
        (
            [WindowId::Vendor, WindowId::Inventory, WindowId::Character],
            [(380.0, 120.0), (640.0, 220.0), (980.0, 330.0)],
        )
    };
    for (id, (x, y)) in windows.into_iter().zip(places) {
        let mut s = h.ui.windows.state(id);
        s.pos = Some((x, y));
        h.ui.windows.set_state(id, s);
    }
    // Bottom to top.
    for id in windows {
        h.ui.windows.open(id, -1.0);
    }
    settle(&mut h, &state);
    // The inventory's Filter button: its tooltip over the windows.
    if !apart {
        h.move_to(1148.0, 262.0);
    }
    settle(&mut h, &state);
    let name = if apart {
        "apart-windows.png"
    } else {
        "stacked-windows.png"
    };
    write(&dir.join(name), &h, &art);
}

/// Not a claim: Add New Spells at a scroll vendor with its tooltip, a scroll's menu with Learn All
/// New Spells under the pointer, its question, and the run's bar, into
/// `<PYREAL_UI_SHOTS>/scroll-{vendor,menu,question,reading}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_scroll_learning_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ItemRunKind, ItemRunProgress, ShopRow, ShopView};
    use pyreal_horizon::ui::game::Item;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let me = ObjectId(0x5000_0001);
    let row = |id: u32, name: &str| ShopRow {
        item: ObjectId(id),
        name: name.into(),
        amount: -1,
        price: 250,
        obj_type: pyreal_rules::weenie::item_type::WRITABLE,
        ..ShopRow::default()
    };
    let scroll = |id: u32, name: &str| Item {
        id: ObjectId(id),
        name: name.into(),
        stack: Some(1),
        ..Item::default()
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(me),
        pack: vec![
            scroll(0x8000_0501, "Scroll of Heal Self II"),
            scroll(0x8000_0502, "Scroll of Armor Self III"),
            scroll(0x8000_0503, "Scroll of Heal Self I"),
            scroll(0x8000_0504, "Scroll of Strength Self II"),
        ],
        unknown_scrolls: vec![
            ObjectId(0x8000_0501),
            ObjectId(0x8000_0502),
            ObjectId(0x8000_0504),
        ],
        learnable_scrolls: pyreal_client_contract::view::LearnableScrolls {
            read: vec![
                ObjectId(0x8000_0501),
                ObjectId(0x8000_0502),
                ObjectId(0x8000_0504),
            ],
            ..Default::default()
        },
        shop: Some(ShopView {
            open: true,
            stock: vec![
                row(0x8000_0601, "Scroll of Heal Other II"),
                row(0x8000_0602, "Scroll of Imperil Other II"),
                row(0x8000_0603, "Scroll of Harm Other II"),
                row(0x8000_0604, "Scroll of Focus Self II"),
            ],
            sells_scrolls: true,
            new_spells: vec![ObjectId(0x8000_0601), ObjectId(0x8000_0603)],
            total_value: 12_400,
            ..ShopView::default()
        }),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(&state);
    for (id, x, y) in [
        (WindowId::Inventory, 980.0, 60.0),
        (WindowId::Vendor, 200.0, 90.0),
    ] {
        let mut s = h.ui.windows.state(id);
        s.pos = Some((x, y));
        h.ui.windows.set_state(id, s);
    }
    settle(&mut h, &state);
    let vendor =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Vendor)
            .map(|(_, r)| r)
            .expect("the vendor");
    let button = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 140.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .find(|r| vendor.contains(r.x, r.y))
        .expect("Add New Spells");
    h.move_to(button.x + button.w / 2.0, button.y + button.h / 2.0);
    settle(&mut h, &state);
    let around = |r: pyreal_horizon::draw::Rect| {
        Some(pyreal_horizon::draw::Rect::new(
            r.x - 20.0,
            r.y - 20.0,
            r.w + 480.0,
            r.h + 40.0,
        ))
    };
    write_part(&dir.join("scroll-vendor.png"), &h, &art, around(vendor));
    // The menu of the first scroll, the pointer on its second row.
    state.shop = None;
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    let inventory =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Inventory)
            .map(|(_, r)| r)
            .expect("the inventory");
    let tile =
        h.ui.drops
            .iter()
            .find(|(_, t)| {
                matches!(t, Some(pyreal_horizon::ui::kit::Drop::Target(
                    pyreal_client_contract::view::DropTarget::ItemListSlot { index: 0, container, .. }
                )) if *container == me)
            })
            .map(|(r, _)| *r)
            .expect("the first scroll's slot");
    h.ui.windows.item_menu = Some(pyreal_horizon::ui::panels::pad_items::ItemMenu {
        item: state.pack[0].clone(),
        at: tile,
        world: false,
        window: Some(WindowId::Inventory),
    });
    settle(&mut h, &state);
    let menu = h.ui.windows.pad_box.expect("the menu");
    h.move_to(menu.x + menu.w / 2.0, menu.y + 3.0 + 26.0 * 1.5);
    settle(&mut h, &state);
    let tall = Some(pyreal_horizon::draw::Rect::new(
        inventory.x - 20.0,
        inventory.y - 20.0,
        inventory.w + 40.0,
        inventory.h.max(menu.bottom() - inventory.y) + 60.0,
    ));
    write_part(&dir.join("scroll-menu.png"), &h, &art, tall);
    // Choosing it asks.
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    assert!(h.ui.windows.group_asked.is_some(), "the question is up");
    write(&dir.join("scroll-question.png"), &h, &art);
    // A yes, and the run going.
    h.ui.windows.group_asked = None;
    state.item_run = Some(ItemRunProgress {
        kind: ItemRunKind::Learn,
        done: 1,
        total: 3,
    });
    settle(&mut h, &state);
    write_part(&dir.join("scroll-reading.png"), &h, &art, tall);
}

/// Not a claim: Learn All New Spells' question with seven unknown scrolls carried, for each way the
/// game's rule can sort them, into `<PYREAL_UI_SHOTS>/learn-all-{none-left-out,untrained,too-low,
/// both,all-left-out}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_learn_all_questions_for_a_person_to_look_at() {
    use pyreal_client_contract::view::LearnableScrolls;
    use pyreal_horizon::ui::game::Item;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let me = ObjectId(0x5000_0001);
    let names = [
        "Scroll of Heal Self II",
        "Scroll of Armor Self III",
        "Scroll of Strength Self II",
        "Scroll of Focus Self III",
        "Scroll of Flame Bolt II",
        "Scroll of Heal Self VI",
        "Scroll of Blade Protection Self V",
    ];
    let ids: Vec<ObjectId> = (0..7).map(|i| ObjectId(0x8000_0501 + i)).collect();
    let pack: Vec<Item> = ids
        .iter()
        .zip(names)
        .map(|(id, name)| Item {
            id: *id,
            name: name.into(),
            stack: Some(1),
            ..Item::default()
        })
        .collect();
    for (name, read, untrained, too_low) in [
        ("none-left-out", 7, 0, 0),
        ("untrained", 5, 2, 0),
        ("too-low", 5, 0, 2),
        ("both", 4, 2, 1),
        ("all-left-out", 0, 4, 3),
    ] {
        let state = GameState {
            in_world: true,
            name: "Tester".into(),
            player_id: Some(me),
            pack: pack.clone(),
            unknown_scrolls: ids.clone(),
            learnable_scrolls: LearnableScrolls {
                read: ids[..read].to_vec(),
                untrained,
                too_low,
            },
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, -1.0);
        h.frame(&state);
        let mut s = h.ui.windows.state(WindowId::Inventory);
        s.pos = Some((980.0, 60.0));
        h.ui.windows.set_state(WindowId::Inventory, s);
        settle(&mut h, &state);
        let tile =
            h.ui.drops
                .iter()
                .find(|(_, t)| {
                    matches!(t, Some(pyreal_horizon::ui::kit::Drop::Target(
                        pyreal_client_contract::view::DropTarget::ItemListSlot { index: 0, container, .. }
                    )) if *container == me)
                })
                .map(|(r, _)| *r)
                .expect("the first scroll's slot");
        h.ui.windows.item_menu = Some(pyreal_horizon::ui::panels::pad_items::ItemMenu {
            item: state.pack[0].clone(),
            at: tile,
            world: false,
            window: Some(WindowId::Inventory),
        });
        settle(&mut h, &state);
        let menu = h.ui.windows.pad_box.expect("the menu");
        h.move_to(menu.x + menu.w / 2.0, menu.y + 3.0 + 26.0 * 1.5);
        settle(&mut h, &state);
        h.press();
        h.frame(&state);
        h.release();
        h.move_to(0.0, 0.0);
        settle(&mut h, &state);
        assert!(h.ui.windows.group_asked.is_some(), "the question is up");
        let around = pyreal_horizon::draw::Rect::new(640.0, 250.0, 640.0, 330.0);
        write_part(
            &dir.join(format!("learn-all-{name}.png")),
            &h,
            &art,
            Some(around),
        );
    }
}

/// The promotional pictures' window and interface scale.
const PROMO_SCREEN: (f32, f32) = (3840.0, 2160.0);
const PROMO_SCALE: f32 = 2.0;

/// Not a claim: 0.4's interface at twice its size on a 3840x2160 window, for promotional cards,
/// into `<PYREAL_UI_SHOTS>/promo-<scene>.png`, each open window's place printed. The scenes, by
/// `PYREAL_PROMO` (a comma list, default all but `health`): `radar` (with Mini
/// Map), `dungeon`, `select`, `marks`,
/// `sorting`, `manage` (marks, a picked group's drag and Loot Sorting together), `chat`, `monsters`, `health` (over the Caulcano library shot as `PYREAL_UI_BACKDROP`)
/// and `schemes`. `PYREAL_MAP_DATS` names the data files; `PYREAL_PROMO_SCALE` the interface scale
/// (default 2).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
#[allow(clippy::too_many_lines)]
fn draw_the_promotional_pictures_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::options::HorizonOptions;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::panels::marks::Mark;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let scenes = env("PYREAL_PROMO").unwrap_or_else(|| {
        "radar,dungeon,select,marks,sorting,manage,chat,monsters,schemes".into()
    });
    let wants = |s: &str| scenes.split(',').any(|w| w.trim() == s);
    let store = Arc::new(
        pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open"),
    );
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    art.set_ac_store(Arc::clone(&store));
    let k: f32 = env("PYREAL_PROMO_SCALE").map_or(PROMO_SCALE, |s| s.parse().expect("a scale"));
    let harness = |options: HorizonOptions| Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            HorizonOptions {
                scale: Some(k),
                ..options
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: PROMO_SCREEN,
    };
    let shot = |h: &Harness, name: &str| {
        write(&dir.join(format!("promo-{name}.png")), h, &h.ui.art);
        for (id, r) in h.ui.windows.rects(k) {
            println!("{name} {id:?} {} {} {} {}", r.x, r.y, r.w, r.h);
        }
    };
    // Loot with the End of Retail world's names and icons.
    // Tidy joins stacks of one class, so each name has its own (the icon stands in for it).
    let item = |i: u32, name: &str, kind: u32, icon: u32, stack: Option<u32>| Item {
        id: ObjectId(0x8000_0700 + i),
        name: name.into(),
        wcid: icon & 0xFFFF,
        ac_icon: Some(icon),
        stack,
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            stack_size: stack.unwrap_or(1),
            items_capacity: if kind == t::CONTAINER { 24 } else { 0 },
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let loot: Vec<Item> = [
        ("Long Sword", t::MELEE_WEAPON, 0x0600_1661, None),
        ("Kite Shield", t::ARMOR, 0x0600_12F7, None),
        ("Ruby", t::GEM, 0x0600_2C9A, Some(2)),
        (
            "Prismatic Taper",
            t::SPELL_COMPONENTS,
            0x0600_262A,
            Some(80),
        ),
        ("Yumi", t::MISSILE_WEAPON, 0x0600_158F, None),
        ("Mana Potion", t::MISC, 0x0600_32E2, Some(5)),
        ("Chainmail Gauntlets", t::ARMOR, 0x0600_0FCB, None),
        ("Necklace", t::JEWELRY, 0x0600_1550, None),
        ("Salvaged Iron", t::TINKERING_MATERIAL, 0x0600_102C, Some(1)),
        ("Chainmail Hauberk", t::ARMOR, 0x0600_0FC7, None),
        ("Black Opal", t::GEM, 0x0600_2CB3, Some(1)),
        ("Apple", t::FOOD, 0x0600_1049, Some(4)),
        ("Leather Boots", t::ARMOR, 0x0600_0FAE, None),
        ("Mana Potion", t::MISC, 0x0600_32E2, Some(3)),
        ("Platemail Gauntlets", t::ARMOR, 0x0600_0FCD, None),
        ("Lead Scarab", t::SPELL_COMPONENTS, 0x0600_13E7, Some(7)),
        ("Helmet", t::ARMOR, 0x0600_0FCF, None),
        ("Mana Stone", t::MANASTONE, 0x0600_32D0, Some(1)),
        ("Round Shield", t::ARMOR, 0x0600_13FF, None),
        ("Ruby", t::GEM, 0x0600_2C9A, Some(1)),
        ("Bread", t::FOOD, 0x0600_103F, Some(3)),
        ("Ring", t::JEWELRY, 0x0600_14F6, None),
        ("Studded Leather Breastplate", t::ARMOR, 0x0600_121A, None),
        (
            "Prismatic Taper",
            t::SPELL_COMPONENTS,
            0x0600_262A,
            Some(40),
        ),
        ("Throwing Axe", t::MISSILE_WEAPON, 0x0600_10BD, Some(12)),
        ("Salvaged Iron", t::TINKERING_MATERIAL, 0x0600_102C, Some(1)),
    ]
    .into_iter()
    .zip(0u32..)
    .map(|((name, kind, icon, stack), i)| item(i, name, kind, icon, stack))
    .collect();
    let me = ObjectId(0x5000_0001);
    // Side packs with the game's backpack and sack icons.
    let packs: Vec<(Item, Vec<Item>)> = [
        ("Backpack", 0x0600_1BAF),
        ("Backpack", 0x0600_1BAF),
        ("Sack", 0x0600_102C),
        ("Backpack", 0x0600_1BAF),
    ]
    .into_iter()
    .zip(40u32..)
    .map(|((name, icon), i)| (item(i, name, t::CONTAINER, icon, Some(1)), Vec::new()))
    .collect();
    let base = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(me),
        // The player, whom the game draws as its backpack.
        main_pack: Some(Item {
            id: me,
            name: "Tester".into(),
            container: true,
            decoration: Some(SlotDecoration {
                is_player: true,
                ..SlotDecoration::default()
            }),
            ..Item::default()
        }),
        pack: loot.clone(),
        pack_capacity: Some(102),
        side_packs: packs.clone(),
        ..GameState::default()
    };

    if wants("radar") {
        promo_radar(&harness, &shot, map_of(Arc::clone(&store)));
    }
    if wants("dungeon") {
        promo_dungeon(&harness, &shot, &store);
    }
    if wants("select") {
        let mut h = harness(HorizonOptions::default());
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &base);
        h.ui.windows.picked = [1, 6, 9, 12, 14, 22]
            .into_iter()
            .map(|i| loot[i].id)
            .collect();
        settle(&mut h, &base);
        shot(&h, "select");
    }
    if wants("marks") {
        let mut h = harness(HorizonOptions::default());
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &base);
        for (i, mark) in [
            (0, Mark::Keep),
            (7, Mark::Keep),
            (17, Mark::Keep),
            (14, Mark::Junk),
            (16, Mark::Junk),
            (20, Mark::Junk),
            (18, Mark::Junk),
        ] {
            h.ui.windows.marks.set(&loot[i], Some(mark));
        }
        settle(&mut h, &base);
        shot(&h, "marks-before");
        let Some(pyreal_client_contract::UiRequest::ItemRun { steps, .. }) =
            h.ui.windows.tidy_request(&base, 0)
        else {
            panic!("a tidy to show");
        };
        let tidied = GameState {
            pack: tidy_steps(&loot, &steps),
            ..base.clone()
        };
        settle(&mut h, &tidied);
        shot(&h, "marks-tidied");
        {
            use pyreal_horizon::ui::panels::pack_filter::{Attr, Rule, Test};
            h.ui.windows.pack_filter.rules = vec![Rule {
                attr: Attr::Kind,
                test: Test::Is,
                value: "armor".into(),
            }];
        }
        show_filter(&mut h, true);
        settle(&mut h, &tidied);
        shot(&h, "marks-filter");
    }
    if wants("sorting") {
        use pyreal_horizon::ui::panels::sort::{SortBy, SortRule};
        let mut h = harness(HorizonOptions {
            sort_loot: true,
            ..HorizonOptions::default()
        });
        h.ui.windows.open(WindowId::Inventory, 0.0);
        settle(&mut h, &base);
        for (pack, by) in [
            (0, SortBy::Kind(t::TINKERING_MATERIAL)),
            (1, SortBy::Kind(t::GEM)),
            (3, SortBy::Kind(t::SPELL_COMPONENTS)),
            (2, SortBy::Mark(Mark::Junk)),
        ] {
            h.ui.windows.sort_rules.add(SortRule {
                pack: packs[pack].0.id,
                by,
            });
        }
        h.ui.windows.marks.set(&loot[14], Some(Mark::Junk));
        h.ui.windows.marks.set(&loot[18], Some(Mark::Junk));
        h.ui.windows.open(WindowId::LootSorting, 0.0);
        settle(&mut h, &base);
        let sorting =
            h.ui.windows
                .rects(k)
                .into_iter()
                .find(|(w, _)| *w == WindowId::LootSorting)
                .map(|(_, r)| r)
                .expect("the Loot Sorting window");
        // The pointer on the second rule, the gems', outlines what it would move.
        h.move_to(sorting.x + 40.0 * k, sorting.y + 142.0 * k);
        settle(&mut h, &base);
        shot(&h, "sorting");
    }
    if wants("manage") {
        promo_manage(&harness, &shot, &loot, &packs, &base);
    }
    if wants("chat") {
        promo_chat(&harness, &shot);
    }
    if wants("monsters") {
        promo_monsters(&harness, &shot);
    }
    if wants("health") {
        promo_health(&harness, &shot);
    }
    if wants("schemes") {
        use pyreal_horizon::ui::scheme::ColourScheme;
        for scheme in ColourScheme::ALL {
            let mut h = harness(HorizonOptions {
                colour_scheme: scheme,
                ..HorizonOptions::default()
            });
            let mut state = GameState {
                level: 60,
                total_xp: 1_234_567,
                xp_this: Some(40_000),
                xp_next: Some(100_000),
                health: pyreal_horizon::ui::game::Vital {
                    current: 287,
                    max: 350,
                },
                stamina: pyreal_horizon::ui::game::Vital {
                    current: 410,
                    max: 410,
                },
                mana: pyreal_horizon::ui::game::Vital {
                    current: 125,
                    max: 300,
                },
                burden: Some(0.62),
                ..base.clone()
            };
            promo_chat_lines(&mut h, &mut state);
            h.ui.windows.open(WindowId::Inventory, 0.0);
            settle(&mut h, &state);
            shot(&h, &format!("scheme-{}", scheme.word()));
        }
    }
}

/// The tidied pack with Keep and Junk marks, Loot Sorting's rules open beside it, and the gems and
/// jewellery picked as a group and dragged over the empty slots.
fn promo_manage(
    harness: &dyn Fn(pyreal_horizon::options::HorizonOptions) -> Harness,
    shot: &dyn Fn(&Harness, &str),
    loot: &[pyreal_horizon::ui::game::Item],
    packs: &[(
        pyreal_horizon::ui::game::Item,
        Vec<pyreal_horizon::ui::game::Item>,
    )],
    base: &GameState,
) {
    use pyreal_client_contract::view::DropTarget;
    use pyreal_horizon::options::HorizonOptions;
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_horizon::ui::panels::marks::Mark;
    use pyreal_horizon::ui::panels::sort::{SortBy, SortRule};
    use pyreal_rules::weenie::item_type as t;
    let mut h = harness(HorizonOptions {
        sort_loot: true,
        ..HorizonOptions::default()
    });
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, base);
    for (i, mark) in [
        (0, Mark::Keep),
        (7, Mark::Keep),
        (17, Mark::Keep),
        (14, Mark::Junk),
        (16, Mark::Junk),
        (20, Mark::Junk),
        (18, Mark::Junk),
    ] {
        h.ui.windows.marks.set(&loot[i], Some(mark));
    }
    for (pack, by) in [
        (0, SortBy::Kind(t::TINKERING_MATERIAL)),
        (1, SortBy::Kind(t::GEM)),
        (3, SortBy::Kind(t::SPELL_COMPONENTS)),
        (2, SortBy::Mark(Mark::Junk)),
    ] {
        h.ui.windows.sort_rules.add(SortRule {
            pack: packs[pack].0.id,
            by,
        });
    }
    settle(&mut h, base);
    let Some(pyreal_client_contract::UiRequest::ItemRun { steps, .. }) =
        h.ui.windows.tidy_request(base, 0)
    else {
        panic!("a tidy to show");
    };
    let state = GameState {
        pack: tidy_steps(loot, &steps),
        ..base.clone()
    };
    h.ui.windows.open(WindowId::LootSorting, 0.0);
    settle(&mut h, &state);
    // The gems and jewellery, picked as a group.
    let gems: Vec<_> = state
        .pack
        .iter()
        .filter(|i| {
            i.decoration
                .as_ref()
                .is_some_and(|d| d.obj_type == t::GEM || d.obj_type == t::JEWELRY)
        })
        .map(|i| i.id)
        .collect();
    h.ui.windows.picked.clone_from(&gems);
    settle(&mut h, &state);
    let place = |h: &Harness, want: &dyn Fn(&DropTarget) -> bool| {
        h.ui.drops
            .iter()
            .rev()
            .find(|(_, t)| matches!(t, Some(Drop::Target(d)) if want(d)))
            .map(|(r, _)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
            .expect("on screen")
    };
    let first = state
        .pack
        .iter()
        .position(|i| i.id == gems[0])
        .expect("a gem");
    let from = place(
        &h,
        &|d| matches!(d, DropTarget::ItemListSlot { index, .. } if *index as usize == first),
    );
    // Over the empty slots, a slot being 100 pixels at the promotional scale.
    let to = (from.0 + 250.0, from.1 + 250.0);
    h.move_to(from.0, from.1);
    h.press();
    h.frame(&state);
    h.input.pressed[0] = false;
    h.move_to(to.0, to.1);
    for _ in 0..5 {
        h.frame(&state);
    }
    shot(&h, "manage");
}

/// The main pack after Tidy's `steps`, as the game answers them (stacks of 100 at most).
fn tidy_steps(
    pack: &[pyreal_horizon::ui::game::Item],
    steps: &[pyreal_client_contract::view::ItemStep],
) -> Vec<pyreal_horizon::ui::game::Item> {
    use pyreal_client_contract::view::ItemStep;
    let mut items = pack.to_vec();
    let mut next = 0;
    let at = |items: &[pyreal_horizon::ui::game::Item], id| items.iter().position(|i| i.id == id);
    for step in steps {
        match *step {
            ItemStep::Merge { item, into } => {
                let (Some(a), Some(b)) = (at(&items, item), at(&items, into)) else {
                    continue;
                };
                let room = 100 - items[b].stack.unwrap_or(1);
                let amount = items[a].stack.unwrap_or(1).min(room);
                items[b].stack = items[b].stack.map(|s| s + amount);
                items[a].stack = items[a].stack.map(|s| s - amount);
                for i in [a, b] {
                    let n = items[i].stack.unwrap_or(1);
                    if let Some(d) = items[i].decoration.as_mut() {
                        d.stack_size = n;
                    }
                }
                if items[a].stack == Some(0) {
                    items.remove(a);
                }
            }
            ItemStep::Arrange { item, .. } => {
                if let Some(i) = at(&items, item) {
                    let it = items.remove(i);
                    items.insert(next.min(items.len()), it);
                    next += 1;
                }
            }
            _ => {}
        }
    }
    items
}

/// The lines in the promotional pictures' chat, with its tabs: Main, Combat, Allegiance,
/// Fellowship, Global, Trade and Loot.
fn promo_chat_lines(h: &mut Harness, state: &mut GameState) -> (u32, u32) {
    use pyreal_horizon::ui::game::ChatLine;
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    let tabs = &mut h.ui.hud.log.tabs;
    let last = tabs.in_window(0).last().copied();
    let trade = tabs.add(last, 0);
    tabs.rename(trade, "Trade");
    let loot = tabs.add(Some(trade), 0);
    tabs.rename(loot, "Loot");
    let line = |chat_type, text: &str| ChatLine {
        chat_type,
        text: text.into(),
        window: 0,
    };
    state.new_chat = vec![
        line(5, "Welcome to Asheron's Call!"),
        line(
            2,
            "<Tell:IIDString:1342177283:Borin>Borin<\\Tell> says, \"Anyone heading to the Shoushi drudges?\"",
        ),
        line(
            19,
            "[Fellowship] <Tell:IIDString:1342177284:Mira>Mira<\\Tell> says, \"Healing up, one sec\"",
        ),
        line(
            21,
            "You hit the drudge prowler for 12 points of slashing damage!",
        ),
        line(
            2,
            "<Tell:IIDString:1342177285:Tolan>Tolan<\\Tell> says, \"WTS Ivory Long Sword, 40k\"",
        ),
        line(
            3,
            "<Tell:IIDString:1342177282:Alba>Alba<\\Tell> tells you, \"Yes, 40k each. Where are you?\"",
        ),
        line(4, "You tell Kaelis, \"On my way to Holtburg\""),
    ];
    h.frame(state);
    state.new_chat.clear();
    (trade, loot)
}

/// The radar at Holtburg with the rings, the shapes and Mini Map over `map`.
fn promo_radar(
    harness: &dyn Fn(pyreal_horizon::options::HorizonOptions) -> Harness,
    shot: &dyn Fn(&Harness, &str),
    map: Arc<pyreal_scene::world_map::WorldMap>,
) {
    use pyreal_horizon::ui::awareness::{MiniMap, RadarMarkers, RadarRings, Settings};
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_horizon::ui::panels::map::spot_in;
    use pyreal_primitives::ObjectId;
    let (cell, x, y) = (0xA9B4_0023, 96.0, 60.0);
    let here = spot_in(cell, x, y);
    let blip = |id: u32, dx: f32, dy: f32, kind: BlipKind, colour: u32| Blip {
        id: ObjectId(id),
        dx,
        dy,
        kind,
        colour,
        shape: 0,
        name: format!("Thing {id}"),
    };
    #[allow(clippy::cast_possible_truncation)]
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        radar_range: 75.0,
        here: Some(here),
        cell: Some(cell),
        local: Some((x, y, 0.0)),
        coords: Some((here.0 as f32, here.1 as f32)),
        blips: vec![
            blip(1, 18.0, 30.0, BlipKind::Creature, 0xFFFF_9600),
            blip(2, 26.0, 18.0, BlipKind::Selected, 0xFFFF_9600),
            blip(3, -34.0, 41.0, BlipKind::Creature, 0xFFFF_9600),
            blip(4, -40.0, -26.0, BlipKind::Player, 0xFFFF_FFFF),
            blip(5, 8.0, -46.0, BlipKind::Npc, 0xFFFF_FF00),
            blip(6, 16.0, -50.0, BlipKind::Npc, 0xFFFF_FF00),
            blip(7, -52.0, 8.0, BlipKind::Portal, 0xFFC0_70FF),
            blip(8, 42.0, 40.0, BlipKind::Item, 0xFFE0_E0E0),
            blip(9, -14.0, 54.0, BlipKind::Item, 0xFFE0_E0E0),
        ],
        targets: vec![blip(2, 26.0, 18.0, BlipKind::Creature, 0)],
        blip_bits: [(6, 0x200), (8, 0x2000), (9, 0x1000)]
            .into_iter()
            .map(|(id, b)| (ObjectId(id), b))
            .collect(),
        ..GameState::default()
    };
    state.target = Some(pyreal_horizon::ui::game::Target {
        id: ObjectId(2),
        name: "Thing 2".into(),
        ..Default::default()
    });
    let mut h = harness(Default::default());
    h.ui.options.awareness = Settings {
        radar_rings: RadarRings::Far,
        radar_markers: RadarMarkers::Shapes,
        mini_map: MiniMap::Outdoors,
        ..Settings::default()
    };
    // The player's corpse south-west of the radar's reach, for the headstone on its rim, marked
    // once the first frame has loaded the character's waypoints.
    h.ui.windows.map_view.show(pyreal_scene::world_map::Built {
        map,
        overview: None,
    });
    h.frame(&state);
    let corpse = pyreal_horizon::ui::corpse::Corpse {
        ns: here.0 - 0.5,
        ew: here.1 - 0.35,
        in_dungeon: false,
        cell: None,
        z: None,
    };
    h.ui.windows.waypoints.corpse.mark(corpse, 0.0);
    for _ in 0..10 {
        h.frame(&state);
    }
    shot(&h, "radar");
}

/// Holtburg Dungeon's third level from the bottom on the Map's Dungeon tab, half its rooms walked
/// through, and under the radar.
fn promo_dungeon(
    harness: &dyn Fn(pyreal_horizon::options::HorizonOptions) -> Harness,
    shot: &dyn Fn(&Harness, &str),
    store: &pyreal_dat::RetailDatStore,
) {
    use pyreal_horizon::ui::awareness::{MiniMap, RadarMarkers, Settings};
    use pyreal_horizon::ui::game::{Blip, BlipKind};
    use pyreal_primitives::ObjectId;
    let floors = pyreal_horizon::ui::dungeon::read_floors(store, 0x01F6, 0x0100)
        .expect("Holtburg Dungeon's rooms");
    let mut h = harness(Default::default());
    h.ui.options.awareness = Settings {
        mini_map: MiniMap::Dungeons,
        radar_markers: RadarMarkers::Shapes,
        ..Settings::default()
    };
    let level = floors.levels.len().saturating_sub(3);
    let rooms = floors.rooms_on(level);
    let blip = |id: u32, dx: f32, dy: f32, kind: BlipKind| Blip {
        id: ObjectId(id),
        dx,
        dy,
        kind,
        colour: 0,
        shape: 0,
        name: if kind == BlipKind::Portal {
            "Portal to Holtburg".into()
        } else {
            "Drudge Skulker".into()
        },
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "test:1".into(),
        in_dungeon: true,
        radar_range: 75.0,
        heading: 40.0,
        targets: vec![
            blip(1, 8.0, 6.0, BlipKind::Creature),
            blip(2, 14.0, -4.0, BlipKind::Creature),
            blip(3, -16.0, 22.0, BlipKind::Creature),
            blip(4, 30.0, -40.0, BlipKind::Portal),
        ],
        ..GameState::default()
    };
    state.blips.clone_from(&state.targets);
    // Two Drudge Skulkers killed: their kill lines and corpses, which the game's radar leaves out.
    for (id, dx, dy) in [(11, -24.6, -33.5), (12, 24.5, -20.6)] {
        state.targets.push(Blip {
            name: "Corpse of Drudge Skulker".into(),
            ..blip(id, dx, dy, BlipKind::Item)
        });
        state.blip_bits.insert(ObjectId(id), 0x2000);
        state.new_chat.push(pyreal_horizon::ui::game::ChatLine {
            chat_type: 0,
            text: "You killed Drudge Skulker!".into(),
            window: 0,
        });
    }
    let walk: Vec<u16> = rooms.iter().copied().step_by(2).collect();
    let end = walk[walk.len() / 2];
    for room in walk.iter().copied().chain([end]) {
        let (x, y, z) = floors.spot_in(room).unwrap_or((0.0, 0.0, 0.0));
        state.cell = Some(0x01F6_0000 | u32::from(room));
        state.local = Some((x, y, z + 0.5));
        h.frame(&state);
        state.new_chat.clear();
    }
    let start = std::time::Instant::now();
    while h.ui.windows.dungeon.floors.is_none() && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.ui.windows.open(WindowId::Map, 0.0);
    h.ui.windows.dungeon.sight.zoom = std::env::var("PYREAL_PROMO_DUNGEON_ZOOM")
        .ok()
        .and_then(|z| z.parse().ok())
        .unwrap_or(1.6);
    settle(&mut h, &state);
    shot(&h, "dungeon");
    h.ui.windows.dungeon.spoilers = true;
    for _ in 0..5 {
        h.frame(&state);
    }
    shot(&h, "dungeon-all");
}

/// Settings > Chat > Rules with four rules, the fourth chosen and tried, and the chat with its
/// tabs, Trade and Loot among them.
fn promo_chat(
    harness: &dyn Fn(pyreal_horizon::options::HorizonOptions) -> Harness,
    shot: &dyn Fn(&Harness, &str),
) {
    use pyreal_horizon::chat_rules::{ChatRules, Colouring, Find, Rule, Swatch, Then};
    let mut h = harness(Default::default());
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    h.frame(&state);
    let mut rules = ChatRules::default();
    for (_, r) in pyreal_horizon::chat_rules::common().into_iter().take(2) {
        rules.add(r);
    }
    // The tabs the rules name are added first, as the lines' own function adds them.
    let trade_loot = {
        let tabs = &mut h.ui.hud.log.tabs;
        let last = tabs.in_window(0).last().copied();
        let trade = tabs.add(last, 0);
        tabs.rename(trade, "Trade");
        let loot = tabs.add(Some(trade), 0);
        tabs.rename(loot, "Loot");
        (trade, loot)
    };
    rules.add(Rule {
        find: Find::Contains,
        text: "WTS".into(),
        then: Then::AlsoShowIn,
        tab: Some(trade_loot.0),
        colouring: Colouring::FoundText,
        swatch: Swatch::Gold,
        ..Rule::new(0)
    });
    rules.add(Rule {
        find: Find::StartsWith,
        text: "You obtain".into(),
        within: Some("Gameplay".into()),
        then: Then::MoveTo,
        tab: Some(trade_loot.1),
        colouring: Colouring::WholeLine,
        swatch: Swatch::Green,
        ..Rule::new(0)
    });
    h.ui.options.chat_rules = rules;
    state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
        .iter()
        .map(|id| pyreal_horizon::ui::game::ChatWindow {
            id: *id,
            filter: pyreal_horizon::ui::chat::default_filter(*id),
            title: None,
        })
        .collect();
    let line = |chat_type, text: &str| pyreal_horizon::ui::game::ChatLine {
        chat_type,
        text: text.into(),
        window: 0,
    };
    state.new_chat = vec![
        line(5, "Welcome to Asheron's Call!"),
        line(
            2,
            "<Tell:IIDString:1342177283:Borin>Borin<\\Tell> says, \"Anyone heading to the Shoushi drudges?\"",
        ),
        line(
            19,
            "[Fellowship] <Tell:IIDString:1342177284:Mira>Mira<\\Tell> says, \"Healing up, one sec\"",
        ),
        line(
            2,
            "<Tell:IIDString:1342177285:Tolan>Tolan<\\Tell> says, \"WTS Ivory Long Sword, 40k\"",
        ),
        line(0, "You obtain 30 iron."),
        line(
            3,
            "<Tell:IIDString:1342177282:Alba>Alba<\\Tell> tells you, \"Yes, 40k each. Where are you?\"",
        ),
        line(4, "You tell Kaelis, \"On my way to Holtburg\""),
        line(
            2,
            "<Tell:IIDString:1342177286:Wren>Wren<\\Tell> says, \"WTS Black Opal, 20k or best offer\"",
        ),
        line(0, "You obtain 2 Peppermint Sticks."),
        line(0, "You obtain Leather Gauntlets."),
    ];
    // Loot in a window of its own.
    h.ui.hud.log.tabs.move_to(trade_loot.1, None);
    h.frame(&state);
    state.new_chat.clear();
    settle(&mut h, &state);
    shot(&h, "chat-log");
    for r in h.ui.hud.log.popped_rects() {
        println!("chat-log popped {} {} {} {}", r.x, r.y, r.w, r.h);
    }
    println!(
        "chat-log dock {} {} {} {}",
        h.ui.hud.log.dock.x, h.ui.hud.log.dock.y, h.ui.hud.log.dock.w, h.ui.hud.log.dock.h
    );
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = 1;
    h.ui.windows.options_page.chat_rules_open = true;
    h.ui.windows.options_page.chat_rule = Some(3);
    h.ui.windows.options_page.chat_rule_try = "WTS Black Opal, 20k".into();
    settle(&mut h, &state);
    shot(&h, "chat-rules");
}

/// The Journal's Spawns tab on a Drudge Prowler whose spawn regions are shown, then the map
/// showing them beside a Mosswart's.
#[allow(clippy::cast_precision_loss)]
fn promo_monsters(
    harness: &dyn Fn(pyreal_horizon::options::HorizonOptions) -> Harness,
    shot: &dyn Fn(&Harness, &str),
) {
    use pyreal_horizon::ui::monsters::{Kind, Loot, Monster, Place, Tally};
    use pyreal_horizon::ui::panels::map::{map_pixel, OVERVIEW_KEY};
    use pyreal_horizon::ui::panels::JournalTab;
    use pyreal_horizon::ui::spawns;
    use pyreal_primitives::num::math::{cosf, sinf};
    let wall = 1_763_380_800;
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        wall,
        coords: Some((41.2, 32.0)),
        ..GameState::default()
    };
    let mut seed = 11u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((seed >> 8) & 0xFFFF) as f32 / 65_535.0
    };
    let mut scatter = |areas: &mut Vec<spawns::Area>, at: (f32, f32), size: (f32, f32), n: u32| {
        for i in 0..n {
            let (a, r) = (next() * std::f32::consts::TAU, next().sqrt());
            let p = (at.0 + size.0 * r * sinf(a), at.1 + size.1 * r * cosf(a));
            spawns::record(areas, p, wall - u64::from(i) * 60, true, None);
        }
    };
    let mut prowler_regions = Vec::new();
    scatter(&mut prowler_regions, (41.2, 32.0), (0.6, 0.9), 120);
    scatter(&mut prowler_regions, (39.8, 34.4), (0.5, 0.6), 60);
    let mut moss_regions = Vec::new();
    scatter(&mut moss_regions, (42.9, 35.2), (0.5, 0.7), 80);
    scatter(&mut moss_regions, (40.4, 31.0), (0.4, 0.4), 40);
    let place = |ns: f32, ew: f32, times: u32, ago: u64| Place {
        ns,
        ew,
        dungeon: None,
        times,
        last: wall - ago,
    };
    let tally = |kind, hits, total, highest| Tally {
        kind,
        hits,
        total,
        highest,
    };
    let loot = |name: &str, found: u64, corpses: u32| Loot {
        name: name.into(),
        found,
        corpses,
    };
    let prowler = Monster {
        name: "Drudge Prowler".into(),
        first_seen: wall - 3 * 86_400,
        last_seen: wall,
        seen: 130,
        places: vec![
            place(41.2, 32.0, 88, 0),
            place(39.8, 34.4, 40, 3_600),
            place(40.6, 33.2, 2, 86_400),
        ],
        kills: 97,
        paid_kills: 95,
        kill_xp: 95_000,
        kill_seconds: 400.0,
        timed_kills: 95,
        corpses: 80,
        pyreals: 3_204,
        pyreal_corpses: 70,
        most_pyreals: 112,
        loot: vec![
            loot("Peppermint Stick", 19, 19),
            loot("Brown Beans", 12, 11),
            loot("Drudge Charm", 8, 8),
            loot("Leather Gauntlets", 4, 4),
        ],
        dealt: vec![
            tally(Kind::Slash, 320, 4_480, 31),
            tally(Kind::Fire, 90, 1_980, 38),
        ],
        taken: vec![tally(Kind::Bludgeon, 161, 966, 14)],
        your_blows: 320,
        it_evaded: 40,
        it_resisted: 3,
        its_blows: 220,
        you_evaded: 60,
        regions: prowler_regions,
        ..Monster::default()
    };
    let other = |name: &str, kills: u32, ago: u64| Monster {
        name: name.into(),
        kills,
        seen: 3,
        last_seen: wall - ago,
        ..Monster::default()
    };
    let mut h = harness(Default::default());
    h.frame(&state);
    let m = &mut h.ui.windows.monsters.by_name;
    for x in [
        prowler,
        Monster {
            regions: moss_regions,
            seen: 80,
            ..other("Mosswart Worshipper", 31, 900)
        },
        other("Drudge Skulker", 51, 120),
        other("Drudge Sorcerer", 9, 130),
        other("Mite Scion", 14, 5_000),
        other("Reedshark", 4, 9_000),
        other("Young Banderling", 0, 720),
        other("Drudge Robber Baron", 1, 1_260),
        other("Chicken", 0, 740),
        other("Sandstone Golem", 2, 15_000),
        other("Old Bones", 1, 14_800),
    ] {
        m.insert(x.name.to_lowercase(), x);
    }
    let picks = &mut h.ui.windows.monsters.picks;
    picks.add("Drudge Prowler", false).expect("room");
    picks.add("Mosswart Worshipper", false).expect("room");
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Spawns);
    settle(&mut h, &state);
    shot(&h, "monsters-journal");
    h.ui.windows.close(WindowId::Journal);
    h.ui.windows.open(WindowId::Map, 0.0);
    let start = std::time::Instant::now();
    while h.ui.art.lookup(OVERVIEW_KEY).is_none() && start.elapsed().as_secs() < 60 {
        h.frame(&state);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let zoom: f32 = std::env::var("PYREAL_PROMO_MAP_ZOOM")
        .ok()
        .and_then(|z| z.parse().ok())
        .unwrap_or(100.0);
    let view = &mut h.ui.windows.map_view;
    view.centre = map_pixel(41.4, 33.4);
    view.zoom = zoom;
    for _ in 0..60 {
        h.frame(&state);
    }
    shot(&h, "monsters-map");
}

/// The names of the creatures in the Caulcano library shot (`PYREAL_UI_BACKDROP`), the Flamma in front
/// selected and debuffed with its health bar, frost arrows' numbers rising over the Magma Golem
/// Exarch, the missile stance with its arrows over the stance button, and the Experience Tracker
/// after an hour's hunt.
fn promo_health(
    harness: &dyn Fn(pyreal_horizon::options::HorizonOptions) -> Harness,
    shot: &dyn Fn(&Harness, &str),
) {
    use pyreal_client_contract::view::SlotDecoration;
    use pyreal_client_model::chat::text_type;
    use pyreal_horizon::draw::{Rect, Spot};
    use pyreal_horizon::ui::awareness::{HealthBars, Settings};
    use pyreal_horizon::ui::combat_numbers::{Element, Hit, Number, Over, Shown, Side};
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::game::{BlipKind, ChatLine, Nameplate, Relation, Target, Vital};
    use pyreal_horizon::ui::plates::Assessed;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::slots::loc;
    let k = PROMO_SCALE;
    // Each creature's name, where its head stands in the shot, and how near it is.
    let creatures = [
        ("Flamma", 1370.0, 1300.0, 1.0),
        ("Hellfire", 2410.0, 925.0, 0.9),
        ("Inferno", 1600.0, 915.0, 0.7),
        ("Magma Golem Exarch", 1880.0, 750.0, 0.85),
    ];
    let ids: Vec<ObjectId> = (0u32..4).map(|i| ObjectId(0x8300_0801 + i)).collect();
    let plates: Vec<Nameplate> = creatures
        .iter()
        .zip(&ids)
        .map(|(&(name, x, y, nearness), &id)| Nameplate {
            id,
            name: name.into(),
            x,
            y,
            kind: BlipKind::Creature,
            selected: false,
            bounds: Rect::new(x - 40.0 * k, y, 80.0 * k, 200.0 * k),
            distance: Some(12.0),
            nearness,
        })
        .collect();
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        radar_range: 75.0,
        level: 126,
        total_xp: 4_000_000_000,
        xp_this: Some(40_000_000),
        xp_next: Some(100_000_000),
        luminance: (0, 1_000_000),
        deaths: Some(1),
        clock: 100_000.0,
        health: Vital {
            current: 410,
            max: 500,
        },
        stamina: Vital {
            current: 300,
            max: 470,
        },
        mana: Vital {
            current: 280,
            max: 400,
        },
        nameplates: plates,
        combat_mode: pyreal_client_contract::combat_mode::MISSILE,
        ..GameState::default()
    };
    // The End of Retail Shortbow and its arrows.
    let gear = |n: u32, name: &str, icon: u32, worn: u32, stack: u32| Item {
        id: ObjectId(0x8000_0600 + n),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(stack),
        worn,
        equip_locations: worn,
        useability: 0,
        ammo_type: 1,
        decoration: Some(SlotDecoration {
            obj_type: 0x100,
            icon_id: icon,
            stack_size: stack,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    state.equipped = vec![
        gear(0, "Shortbow", 0x0600_1599, loc::MISSILE_WEAPON, 1),
        gear(1, "Arrow", 0x0600_10E6, loc::MISSILE_AMMO, 187),
    ];
    state.assessed.insert(
        ids[0],
        Assessed {
            max_health: Some(135),
            level: Some(60),
        },
    );
    state.assessed.insert(
        ids[1],
        Assessed {
            max_health: Some(540),
            level: Some(115),
        },
    );
    let mut h = harness(pyreal_horizon::options::HorizonOptions {
        combat_ammo: true,
        ..Default::default()
    });
    h.ui.options.awareness = Settings {
        health_bars: HealthBars::Target,
        ..Settings::default()
    };
    h.ui.options.experience_tracker = true;
    // An hour and twelve minutes of hunting, a kill every twenty seconds.
    let rates = &mut h.ui.windows.xp_tracker.rates;
    rates.follow(&state, 0.0, &[]);
    let mut t = 0.0;
    let mut n = 0u32;
    while t < 4_320.0 {
        t += 20.0;
        n += 1;
        rates.follow(&state, t, &["Flamma".to_owned()]);
        state.total_xp += 1_860_000 + u64::from(n % 7) * 30_000;
        state.luminance.0 += 1_800;
        rates.follow(&state, t + 1.0, &[]);
        rates.follow(&state, t + 10.0, &[]);
    }
    state.xp_this = Some(52_000_000);
    h.ui.time = t + 12.0;
    // The Hellfire selected first, then the Flamma in front, which the player debuffs.
    state.target = Some(Target {
        id: ids[1],
        name: "Hellfire".into(),
        relation: Relation::Hostile,
        health: Some(0.71),
        level: Some(115),
        ..Target::default()
    });
    state.nameplates[1].selected = true;
    state.nameplates[1].kind = BlipKind::Selected;
    for _ in 0..5 {
        h.frame(&state);
    }
    state.nameplates[1].selected = false;
    state.nameplates[1].kind = BlipKind::Creature;
    state.nameplates[0].selected = true;
    state.nameplates[0].kind = BlipKind::Selected;
    state.target = Some(Target {
        id: ids[0],
        name: "Flamma".into(),
        relation: Relation::Engaged,
        health: Some(0.46),
        level: Some(60),
        ..Target::default()
    });
    for (ty, text) in [
        (
            text_type::MAGIC,
            "You cast Fire Vulnerability Other VI on Flamma",
        ),
        (text_type::MAGIC, "You cast Imperil Other VI on Flamma"),
        (text_type::MAGIC, "You cast Slowness Other VI on Flamma"),
        (
            text_type::COMBAT_ENEMY,
            "Hellfire hits your chest for 32 points of fire damage!",
        ),
    ] {
        state.new_chat = vec![ChatLine {
            chat_type: u8::try_from(ty).expect("a chat type"),
            text: text.into(),
            window: 0,
        }];
        h.frame(&state);
    }
    state.new_chat.clear();
    for _ in 0..120 {
        h.frame(&state);
    }
    // Frost arrows striking the Exarch, the newest a critical hit.
    for (age, amount, critical) in [(0.85, 214, false), (0.45, 238, false), (0.1, 611, true)] {
        h.ui.hud.combat_numbers.push(Number {
            id: ids[3],
            hit: Hit {
                over: Over::Named("Magma Golem Exarch".into()),
                side: Side::Outgoing,
                shown: Shown::Amount(amount),
                element: Element::Cold,
                critical,
                periodic: false,
            },
            born: h.ui.time - age,
        });
    }
    h.frame(&state);
    h.list.follow(|id, _| {
        let p = state.nameplates.iter().find(|p| p.id == id)?;
        Some(Spot::at(p.x, p.y))
    });
    shot(&h, "health");
}

/// Not a claim: an item's details on hover and in the examine window for a character who does
/// not meet its requirements, one who can wear it but not activate it, and one who meets them all,
/// into `<PYREAL_UI_SHOTS>/equip-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_an_item_the_character_cannot_equip_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{
        ActivationIds, AppraisalView, DropTarget, GameView, WeaponView, WieldRequirementView,
        WielderSkill, WielderView,
    };
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::ObjectId;
    #[derive(Debug)]
    struct View(&'static str, AppraisalView);
    impl GameView for View {
        fn name(&self, _: ObjectId) -> Option<&str> {
            Some(self.0)
        }
        fn appraisal(&self, _: ObjectId) -> Option<AppraisalView> {
            Some(self.1.clone())
        }
    }
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let me = ObjectId(0x5000_0001);
    let id = ObjectId(0x8000_0050);
    // Heavy Weapons `(base, buffed)`, level, Arcane Lore, heritage.
    let character = |heavy: (i32, i32), level: i32, lore: i32, heritage: i32| WielderView {
        name: "Tester".into(),
        level,
        heritage,
        creature_type: 31,
        skills: vec![
            WielderSkill {
                id: 44,
                sac: 2,
                base: heavy.0,
                buffed: heavy.1,
            },
            WielderSkill {
                id: 14,
                sac: 2,
                base: lore,
                buffed: lore,
            },
        ],
        attributes: [(100, 100); 6],
        vitals: [(100, 100); 3],
        ..WielderView::default()
    };
    let req = |requirement: i32, skill: i32, difficulty: i32, subject: &str| WieldRequirementView {
        requirement,
        difficulty,
        skill,
        subject: Some(subject.into()),
    };
    let axe = AppraisalView {
        success: true,
        delivery: 1,
        obj_type: pyreal_rules::weenie::item_type::MELEE_WEAPON,
        value: Some(4200),
        burden: Some(450),
        valid_locations: 0x0010_0000,
        weapon: Some(WeaponView {
            weapon_skill: 44,
            weapon_damage: 38,
            damage_variance: 0.4,
            weapon_time: 40,
            weapon_offense: 1.1,
            ..WeaponView::default()
        }),
        workmanship: Some(8),
        wield_requirements: vec![
            req(1, 44, 300, "Heavy Weapons"),
            req(2, 44, 250, "base Heavy Weapons"),
            req(7, 0, 80, "level"),
        ],
        item_difficulty: Some(200),
        ..AppraisalView::default()
    };
    let ring = AppraisalView {
        success: true,
        delivery: 1,
        obj_type: pyreal_rules::weenie::item_type::JEWELRY,
        value: Some(900),
        burden: Some(30),
        valid_locations: 0x000C_0000,
        ..AppraisalView::default()
    };
    let coat = AppraisalView {
        success: true,
        delivery: 1,
        obj_type: pyreal_rules::weenie::item_type::ARMOR,
        value: Some(3000),
        burden: Some(900),
        valid_locations: 0x0E00,
        armor_level: Some(300),
        armor_mods: Some([1.0, 0.8, 1.2, 0.6, 0.4, 0.6, 0.0, 0.4]),
        activation_ids: ActivationIds::default(),
        ..AppraisalView::default()
    };
    let under = character((220, 260), 60, 120, 1);
    let over = character((270, 320), 90, 250, 1);
    let gear_knight = character((270, 320), 90, 250, 6);
    let low_lore = character((270, 320), 90, 120, 1);
    for (name, title, item, who) in [
        ("equip-unmet.png", "Iron War Axe", &axe, &under),
        ("equip-met.png", "Iron War Axe", &axe, &over),
        ("equip-activate.png", "Iron War Axe", &axe, &low_lore),
        ("equip-ring.png", "Silver Ring", &ring, &over),
        (
            "equip-coat-heritage.png",
            "Chainmail Coat",
            &coat,
            &gear_knight,
        ),
    ] {
        let v = AppraisalView {
            wielder: Some(who.clone()),
            ..item.clone()
        };
        let detail =
            pyreal_horizon::state::examined(&View(title, v.clone()), id).expect("examined");
        let mut state = GameState {
            in_world: true,
            name: "Tester".into(),
            player_id: Some(me),
            pack: vec![Item {
                id,
                name: title.into(),
                stack: Some(1),
                equip_locations: v.valid_locations,
                ..Item::default()
            }],
            examine_opened: true,
            examined: Some(detail.clone()),
            ..GameState::default()
        };
        state.appraised = vec![Appraised::of(id, &v, detail)];
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.windows.open(WindowId::Inventory, 0.0);
        h.frame(&state);
        state.examine_opened = false;
        // The examine window to the left, clear of the pack and its tooltip.
        let mut examine = h.ui.windows.state(WindowId::Examine);
        examine.pos = Some((260.0, 160.0));
        h.ui.windows.set_state(WindowId::Examine, examine);
        settle(&mut h, &state);
        let at =
            h.ui.drops
                .iter()
                .rev()
                .find(|(_, t)| {
                    matches!(
                        t,
                        Some(Drop::Target(DropTarget::ItemListSlot { index: 0, .. }))
                    )
                })
                .map(|(r, _)| *r)
                .expect("the first slot");
        h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
        settle(&mut h, &state);
        write(&dir.join(name), &h, &art);
    }
}

/// Not a claim: command buttons as coloured tiles with their first letters, into
/// `<PYREAL_UI_SHOTS>/command-button-colours-*.png`: the window, the edit rows, the palette, and
/// four buttons on the shortcut bar beside an item, one with its tooltip. The item's picture comes
/// from the data under `PYREAL_TEST_DAT_DIR` when it is there.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_command_button_colours_for_a_person_to_look_at() {
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::command_buttons::{CommandButton, Scope, PALETTE};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let colour = |name: &str| {
        PALETTE
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(0, |(_, c)| *c)
    };
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(store) = pyreal_dat::testing::open_store() {
        art.set_ac_store(Arc::new(store));
    }
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let settle = |h: &mut Harness, state: &GameState| {
        for _ in 0..30 {
            h.frame(state);
        }
    };
    let control = |h: &Harness, label: &str| {
        h.ui.windows
            .buttons_controls
            .iter()
            .find(|(l, _)| l == label)
            .unwrap_or_else(|| panic!("no {label}"))
            .1
    };
    let press = |h: &mut Harness, state: &GameState, r: pyreal_horizon::draw::Rect| {
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(state);
        h.input.down[0] = true;
        h.input.pressed[0] = true;
        h.frame(state);
        h.input.down[0] = false;
        h.input.released[0] = true;
        h.frame(state);
    };
    h.frame(&state);
    h.ui.windows.show_command_buttons(0.0);
    let b = &mut h.ui.windows.command_buttons;
    b.add(
        Scope::Character,
        CommandButton::new("Snow Angel", "*snow angel*").with_colour(colour("Sky")),
    );
    b.add(Scope::Character, CommandButton::new("", "/fixcombat"));
    b.add(
        Scope::World,
        CommandButton::new("Start Bot", "/ra start").with_colour(colour("Green")),
    );
    b.add(
        Scope::World,
        CommandButton::new("Stop Bot", "/ra stop").with_colour(colour("Red")),
    );
    b.add(
        Scope::Everyone,
        CommandButton::new("Home", "@home").with_colour(colour("Gold")),
    );
    settle(&mut h, &state);
    write(&dir.join("command-button-colours-window.png"), &h, &art);
    let r = control(&h, "Edit");
    press(&mut h, &state, r);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write(&dir.join("command-button-colours-editing.png"), &h, &art);
    let r = control(&h, "color 0");
    press(&mut h, &state, r);
    let r = control(&h, "color Violet");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    settle(&mut h, &state);
    write(&dir.join("command-button-colours-palette.png"), &h, &art);
    let r = control(&h, "Cancel");
    press(&mut h, &state, r);
    let r = control(&h, "Done");
    press(&mut h, &state, r);
    // Four on the bar, beside an item shortcut.
    let ids: Vec<u32> =
        h.ui.windows
            .command_buttons
            .all()
            .iter()
            .map(|(_, _, b)| b.id)
            .collect();
    let b = &mut h.ui.windows.command_buttons;
    b.put_on_bar(3, ids[0], None, None);
    b.put_on_bar(4, ids[2], None, None);
    b.put_on_bar(5, ids[4], None, None);
    b.put_on_bar(6, ids[1], None, None);
    state.shortcuts = vec![pyreal_horizon::ui::game::Shortcut {
        index: 0,
        name: "Item".into(),
        object: Some(pyreal_primitives::ObjectId(0x8000_0001)),
        spell: None,
        ac_icon: Some(0x0600_1F88),
        cooldown: None,
        look: None,
    }];
    h.ui.windows.close(WindowId::CommandButtons);
    settle(&mut h, &state);
    let slot =
        h.ui.hud
            .drop_slots
            .iter()
            .find(|(_, s)| *s == 5)
            .map(|(r, _)| *r)
            .expect("slot 6");
    h.move_to(slot.x + slot.w / 2.0, slot.y + slot.h / 2.0);
    settle(&mut h, &state);
    write(&dir.join("command-button-colours-bar.png"), &h, &art);
}

/// Not a claim: Navigate on the Navigation card, into `<PYREAL_UI_SHOTS>/navigate-*.png`: the card
/// with RynthSuite on, on the way there, with RynthSuite off, and greyed with its tooltip on a world that turns Navigate off.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_navigate_on_the_waypoint_card_for_a_person_to_look_at() {
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::waypoint::Waypoint;
    use pyreal_plugin_api::{FeatureRule, WorldPolicy};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let here = (40.4, 34.5);
    #[allow(clippy::cast_possible_truncation)]
    let plain = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        world: Some("Thistledown".into()),
        here: Some(here),
        coords: Some((here.0 as f32, here.1 as f32)),
        radar_range: 75.0,
        ..GameState::preview()
    };
    let mut policy = WorldPolicy::published(Default::default());
    policy.features_default = FeatureRule::Allow;
    policy.features.insert("travel".into(), FeatureRule::Deny);
    let refused = GameState {
        world_policy: Arc::new(policy),
        ..plain.clone()
    };
    let new_harness = |state: &GameState, rynthsuite: bool| {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.options.experience_tracker = true;
        h.ui.options.rynthsuite = rynthsuite;
        h.frame(state);
        h.ui.windows.waypoints.set(Waypoint {
            ns: here.0 + 0.3,
            ew: here.1 + 0.4,
            name: Some("Shoushi".into()),
        });
        h.move_to(0.0, 0.0);
        settle(&mut h, state);
        h
    };
    let right_side = |h: &Harness| {
        let rs: Vec<Rect> = ["minimap", "waypoint", "xp-tracker"]
            .iter()
            .filter_map(|name| {
                h.ui.hud
                    .layout
                    .outlines
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, r)| *r)
            })
            .collect();
        let x0 = rs.iter().map(|r| r.x).fold(f32::MAX, f32::min) - 12.0;
        let y0 = rs.iter().map(|r| r.y).fold(f32::MAX, f32::min) - 12.0;
        let x1 = rs.iter().map(|r| r.right()).fold(f32::MIN, f32::max) + 12.0;
        let y1 = rs.iter().map(|r| r.bottom()).fold(f32::MIN, f32::max) + 12.0;
        Rect::new(
            x0.max(0.0),
            y0.max(0.0),
            (x1 - x0.max(0.0)).min(W as f32),
            y1 - y0.max(0.0),
        )
    };
    let h = new_harness(&plain, true);
    write_part(
        &dir.join("navigate-card.png"),
        &h,
        &art,
        Some(right_side(&h)),
    );
    // On the way there, with the pointer on Navigation.
    let mut h = new_harness(&plain, true);
    let w = &mut h.ui.windows;
    w.navigate.journey = w.waypoints.active.as_ref().map(Into::into);
    let view = &mut w.automation.view;
    view.combat.hunt.to_waypoint = true;
    view.features
        .entry(pyreal_plugin_api::BotFeature::CombatRoute)
        .or_default()
        .on = true;
    h.ui.hud.nav_card = Some(pyreal_horizon::nav_marks::NavCard {
        route: "To Waypoint".into(),
        step: "Waypoint 2 of 5".into(),
        place: Some("40.5N 34.6E. 34 m away.".into()),
        next: Some("Next is waypoint 3.".into()),
        left: Some("158 m left on the route.".into()),
        bearing: Some(0.8),
        metres: Some(34.0),
    });
    settle(&mut h, &plain);
    let r =
        h.ui.windows
            .navigate
            .controls
            .iter()
            .find(|(n, _)| n == "Navigation")
            .map(|(_, r)| *r)
            .expect("Navigation");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    settle(&mut h, &plain);
    write_part(
        &dir.join("navigate-card-on-the-way.png"),
        &h,
        &art,
        Some(right_side(&h)),
    );
    let h = new_harness(&plain, false);
    write_part(
        &dir.join("navigate-card-rynthsuite-off.png"),
        &h,
        &art,
        Some(right_side(&h)),
    );
    let mut h = new_harness(&refused, true);
    let r =
        h.ui.windows
            .navigate
            .controls
            .iter()
            .find(|(n, _)| n == "Navigate")
            .map(|(_, r)| *r)
            .expect("Navigate");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    settle(&mut h, &refused);
    write_part(
        &dir.join("navigate-card-refused.png"),
        &h,
        &art,
        Some(right_side(&h)),
    );
}

/// The Spellbook's Components tab with warnings set, the status row with a low and an out
/// component beside the harmful effects (its tooltip up), and a mage's shop with Fill Components
/// under the pointer. Writes `components-tab.png`, `components-low.png` and
/// `components-vendor.png`; with `PYREAL_MAP_DATS` the components carry their icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_components_tab_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ComponentCategory, ComponentRow, ShopRow, ShopView};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Effect;
    use pyreal_horizon::ui::panels::component_watch::LowComponent;
    use pyreal_primitives::{DataId, ObjectId};
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = env("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let row = |wcid: u32, name: &str, icon: u32, owned: i64, desired: i32| ComponentRow {
        wcid,
        name: name.into(),
        icon: (icon != 0).then_some(DataId(icon)),
        owned,
        desired,
        object: None,
        tier: 0,
    };
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        components: vec![
            ComponentCategory {
                category: 0,
                rows: vec![row(691, "Lead Scarab", 0x0600_13E7, 42, 50)],
            },
            ComponentCategory {
                category: 5,
                rows: vec![row(20631, "Prismatic Taper", 0x0600_262A, 18, 250)],
            },
        ],
        components_kept: vec![(0, row(36634, "Mana Scarab", 0, 0, 10))],
        effects: vec![Effect {
            spell: 0,
            layered: 0,
            name: "Vulnerability Other I".into(),
            ac_icon: 0,
            harmful: true,
            remaining: Some(40.0),
            superseded: false,
        }],
        ..GameState::default()
    };
    state.world_services.era_ui.void_magic = true;
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    // The character's own list is read on its first frame; the warnings go on after.
    h.frame(&state);
    h.ui.windows.component_watch.set_warn(691, 20);
    h.ui.windows.component_watch.set_warn(20631, 25);
    h.ui.windows.component_watch.set_warn(36634, 2);
    h.ui.windows
        .ask(pyreal_horizon::ui::panels::info::Ask::Components, 0.0);
    let mut s = h.ui.windows.state(WindowId::Actions);
    s.pos = Some((200.0, 120.0));
    h.ui.windows.set_state(WindowId::Actions, s);
    h.move_to(1.0, 1.0);
    settle(&mut h, &state);
    let book =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Actions)
            .map(|(_, r)| r)
            .expect("the spellbook");
    let around = |r: pyreal_horizon::draw::Rect, extra: f32| {
        Some(pyreal_horizon::draw::Rect::new(
            r.x - 20.0,
            r.y - 20.0,
            r.w + 40.0 + extra,
            r.h + 40.0,
        ))
    };
    write_part(&dir.join("components-tab.png"), &h, &art, around(book, 0.0));
    // The status row: what the tab's warnings make of the counts.
    state.low_components = vec![
        LowComponent {
            wcid: 20631,
            name: "Prismatic Taper".into(),
            icon: Some(DataId(0x0600_262A)),
            carried: 18,
            warn: 25,
        },
        LowComponent {
            wcid: 36634,
            name: "Mana Scarab".into(),
            icon: None,
            carried: 0,
            warn: 2,
        },
    ];
    h.ui.windows.close(WindowId::Actions);
    let first = (W as f32 - 260.0 - 32.0 - 40.0 - 32.0 / 2.0, 60.0);
    h.move_to(first.0, first.1);
    settle(&mut h, &state);
    let row_part = Some(pyreal_horizon::draw::Rect::new(
        W as f32 - 760.0,
        20.0,
        740.0,
        200.0,
    ));
    write_part(&dir.join("components-low.png"), &h, &art, row_part);
    // A mage's shop.
    let stock = |id: u32, name: &str| ShopRow {
        item: ObjectId(id),
        name: name.into(),
        amount: -1,
        price: 30,
        obj_type: pyreal_rules::weenie::item_type::SPELL_COMPONENTS,
        ..ShopRow::default()
    };
    state.low_components.clear();
    state.shop = Some(ShopView {
        open: true,
        stock: vec![
            stock(0x8000_0601, "Lead Scarab"),
            stock(0x8000_0602, "Prismatic Taper"),
        ],
        sells_components: true,
        total_value: 12_400,
        ..ShopView::default()
    });
    h.ui.windows.open(WindowId::Vendor, -1.0);
    let mut s = h.ui.windows.state(WindowId::Vendor);
    s.pos = Some((200.0, 90.0));
    h.ui.windows.set_state(WindowId::Vendor, s);
    settle(&mut h, &state);
    let vendor =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Vendor)
            .map(|(_, r)| r)
            .expect("the vendor");
    let button = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 130.0).abs() < 0.5 && (r.h - 22.0).abs() < 0.5)
        .find(|r| vendor.contains(r.x, r.y))
        .expect("Fill Components");
    h.move_to(button.x + button.w / 2.0, button.y + button.h / 2.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("components-vendor.png"),
        &h,
        &art,
        around(vendor, 460.0),
    );
}

/// Low-Power Mode's card: Keep Hunting While I Am Away with a tell waiting and the session's XP an
/// hour, a heavy load, the pointer over Leave Low-Power Mode, nothing running, and the last level.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
#[allow(clippy::too_many_lines)]
fn draw_low_power_for_a_person_to_look_at() {
    use pyreal_client_runtime::monitor::Figures;
    use pyreal_horizon::ui::game::{ChatLine, Vital};
    use pyreal_horizon::ui::panels::automation::FeatureView;
    use pyreal_plugin_api::BotFeature;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let wall = 1_800_000_000;
    let figures = Figures {
        cpu_now: 0.02,
        cpu_kept: 0.08,
        kept_secs: 600,
        memory: 610 << 20,
        graphics: Some(431 << 20),
        graphics_freed: Some(1_189 << 20),
        frames: 1,
        watts: 0.24,
        estimated: false,
        normal_watts: Some(2.4),
        low_power: true,
    };
    let base = GameState {
        in_world: true,
        connected: true,
        name: "Aldric".into(),
        world: Some("Thistledown".into()),
        wall,
        coords: Some((33.6, -12.8)),
        health: Vital {
            current: 400,
            max: 400,
        },
        stamina: Vital {
            current: 336,
            max: 400,
        },
        mana: Vital {
            current: 252,
            max: 400,
        },
        monitor: Some(figures),
        new_chat: Vec::new(),
        ..GameState::preview()
    };
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let new_harness = || Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };

    // Keep Hunting While I Am Away, a tell a minute ago.
    let mut h = new_harness();
    h.ui.windows.automation.view.features.insert(
        BotFeature::CombatUnattended,
        FeatureView {
            on: true,
            doing: Some("Hunting round the Holtburg Lifestone.".into()),
            ..FeatureView::default()
        },
    );
    let told = GameState {
        new_chat: vec![ChatLine {
            chat_type: 3,
            text: "Kaelis tells you, \"Strength VII please\"".into(),
            window: 0,
        }],
        wall: wall - 70,
        ..base.clone()
    };
    h.frame(&told);
    // An hour and twelve minutes of hunting at 1,850,000 XP an hour: level 42, half through 43.
    h.ui.time += 4_320.0;
    let card = GameState {
        low_power_for: Some(3_600.0),
        level: 43,
        total_xp: base.total_xp + 2_220_000,
        xp_this: Some(705_000),
        xp_next: Some(1_410_000),
        ..base.clone()
    };
    settle(&mut h, &card);
    write(&dir.join("low-power-card-keep-hunting.png"), &h, &art);

    // The same carrying nearly half as much again as they can.
    let heavy = GameState {
        burden: Some(1.42),
        ..card.clone()
    };
    settle(&mut h, &heavy);
    write(&dir.join("low-power-card-heavy-load.png"), &h, &art);

    // The pointer over Leave Low-Power Mode.
    let leave = h.ui.low_power.leave.expect("the button");
    h.move_to(leave.x + leave.w / 2.0, leave.y + leave.h / 2.0);
    settle(&mut h, &card);
    write(&dir.join("low-power-card-leave-hover.png"), &h, &art);
    h.move_to(0.0, 0.0);

    // The same in its first minute, before the rest frees the graphics memory.
    let first_minute = GameState {
        low_power_for: Some(30.0),
        monitor: Some(Figures {
            graphics: Some(1_620 << 20),
            graphics_freed: None,
            ..figures
        }),
        ..card.clone()
    };
    settle(&mut h, &first_minute);
    write(&dir.join("low-power-card-first-minute.png"), &h, &art);

    // Nothing running, no figures yet.
    let mut h = new_harness();
    settle(
        &mut h,
        &GameState {
            low_power_for: Some(5.0),
            monitor: None,
            ..base.clone()
        },
    );
    write(&dir.join("low-power-card-nothing-running.png"), &h, &art);

    // At the last level, ten minutes into the session with nothing gained.
    let mut h = new_harness();
    let capped = GameState {
        low_power_for: Some(600.0),
        level: 275,
        total_xp: 191_226_310_247,
        xp_this: Some(0),
        xp_next: Some(0),
        xp_capped: true,
        ..base.clone()
    };
    h.frame(&capped);
    h.ui.time += 600.0;
    settle(&mut h, &capped);
    write(&dir.join("low-power-card-level-cap.png"), &h, &art);
}

/// The world list with a world selected at 1920x1080 and 800x600 (the second with a newer release),
/// and with no worlds to select, into `<PYREAL_UI_SHOTS>/world-list-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_world_list_for_a_person_to_look_at() {
    use crate::screens::play_several::{four, view};
    use pyreal_horizon::front_door::UpdateNotice;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (name, screen, selected, update) in [
        ("world-list-1920.png", (1920.0, 1080.0), true, false),
        ("world-list-800.png", (800.0, 600.0), true, true),
        (
            "world-list-none-selected.png",
            (1920.0, 1080.0),
            false,
            false,
        ),
    ] {
        let mut v = view(Vec::new(), four());
        if !selected {
            v.worlds.clear();
            v.last_world = None;
        }
        if update {
            v.update = Some(UpdateNotice {
                version: "0.6.0".into(),
                ..UpdateNotice::default()
            });
        }
        let mut h = Harness::with_built_in_art();
        h.screen = screen;
        h.ui.front_door = Some(v);
        let art = Arc::clone(&h.ui.art);
        h.move_to(4.0, 4.0);
        settle(&mut h, &GameState::default());
        write(&dir.join(name), &h, &art);
    }
}

/// The Release Notes window with a newer release at 1920x1080 and 800x600, and when the notes
/// could not be read, into `<PYREAL_UI_SHOTS>/release-notes-*.png`. `PYREAL_UI_NOTES` names a
/// `patch-notes.json` to show in place of made-up notes.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_release_notes_for_a_person_to_look_at() {
    use crate::screens::release_notes::{opened, releases};
    use pyreal_horizon::front_door::{ReleaseNotesView, ReleaseRow};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let rows = std::env::var_os("PYREAL_UI_NOTES").map_or_else(
        || releases(12),
        |file| {
            let text = std::fs::read(file).expect("the notes");
            let json: serde_json::Value = serde_json::from_slice(&text).expect("notes");
            let word = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
            json["versions"]
                .as_array()
                .expect("versions")
                .iter()
                .map(|v| ReleaseRow {
                    version: word(&v["version"]),
                    date: word(&v["date"]),
                    notes: v["notes"]
                        .as_array()
                        .expect("notes")
                        .iter()
                        .map(word)
                        .collect(),
                })
                .collect()
        },
    );
    let newest = ReleaseNotesView {
        newer: rows.first().map(|r| r.version.clone()),
        releases: rows,
        failed: false,
    };
    let failed = ReleaseNotesView {
        failed: true,
        ..ReleaseNotesView::default()
    };
    for (name, screen, notes) in [
        ("release-notes-1920.png", (1920.0, 1080.0), newest.clone()),
        ("release-notes-800.png", (800.0, 600.0), newest),
        ("release-notes-failed.png", (1280.0, 800.0), failed),
    ] {
        let mut h = opened(notes, screen);
        let art = Arc::clone(&h.ui.art);
        settle(&mut h, &GameState::default());
        write(&dir.join(name), &h, &art);
    }
}

/// The world list with a newer release at 1920x1080, 1280x800, 1366x768 and 800x600 at 100%,
/// 2880x1800 at 150% and 3840x2160 at 200%, into `<PYREAL_UI_SHOTS>/update-notice-<w>x<h>-<scale>.png`, and the
/// top of the sign-in's column at 1920x1080 at each step of an update, into
/// `update-<step>-<n>.png`, and at eight moments of the notice's glow, into `update-glow-<n>.png`. `PYREAL_UI_SET=low_power` draws the glow as Low-Power Mode shows it.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_update_notice_for_a_person_to_look_at() {
    use crate::screens::play_several::{four, view};
    use pyreal_horizon::front_door::{UpdateNotice, UpdateStage};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let low_power = std::env::var("PYREAL_UI_SET").is_ok_and(|v| v.contains("low_power"));
    let state = GameState {
        low_power_for: low_power.then_some(60.0),
        ..GameState::default()
    };
    let harness = |screen: (f32, f32), step: f32| {
        let mut v = view(Vec::new(), four());
        v.update = Some(UpdateNotice {
            version: "0.6.0".into(),
            ..UpdateNotice::default()
        });
        let mut h = Harness::with_built_in_art();
        h.screen = screen;
        h.ui.options.scale = Some(step);
        h.ui.front_door = Some(v);
        h.move_to(4.0, 4.0);
        h
    };
    for (screen, step) in [
        ((1920.0, 1080.0), 1.0),
        ((1280.0, 800.0), 1.0),
        ((1366.0, 768.0), 1.0),
        ((800.0, 600.0), 1.0),
        ((2880.0, 1800.0), 1.5),
        ((3840.0, 2160.0), 2.0),
    ] {
        let mut h = harness(screen, step);
        let art = Arc::clone(&h.ui.art);
        settle(&mut h, &state);
        write(
            &dir.join(format!(
                "update-notice-{}x{}-{step}.png",
                screen.0, screen.1
            )),
            &h,
            &art,
        );
    }
    let column = pyreal_horizon::draw::Rect::new(1480.0, 70.0, 420.0, 180.0);
    let failed = UpdateStage::Failed {
        why: "The download stopped.".into(),
        again: true,
    };
    for (name, stage) in [
        ("offered", UpdateStage::Offered),
        ("downloading", UpdateStage::Downloading { percent: 42 }),
        ("preparing", UpdateStage::Preparing),
        ("stopping", UpdateStage::Stopping),
        ("ready", UpdateStage::Ready),
        ("failed", failed),
    ] {
        for version in ["0.6.0", "0.7.0 Preview 2"] {
            let mut h = harness((1920.0, 1080.0), 1.0);
            let art = Arc::clone(&h.ui.art);
            if let Some(door) = &mut h.ui.front_door {
                door.update = Some(UpdateNotice {
                    version: version.into(),
                    stage: stage.clone(),
                });
            }
            settle(&mut h, &state);
            let file = format!("update-{name}-{}.png", version.len());
            write_part(&dir.join(file), &h, &art, Some(column));
        }
    }
    let mut h = harness((1920.0, 1080.0), 1.0);
    let art = Arc::clone(&h.ui.art);
    settle(&mut h, &state);
    for n in 0..8 {
        h.ui.time = 100.0 + f64::from(n) * 0.5;
        h.frame(&state);
        write_part(
            &dir.join(format!("update-glow-{n}.png")),
            &h,
            &art,
            Some(column),
        );
    }
}

/// The Plugins screen with plugins that name no website, one and many, at 1920x1080 and 800x600,
/// into `<PYREAL_UI_SHOTS>/plugins-<w>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_plugins_screen_for_a_person_to_look_at() {
    use pyreal_horizon::plugin_shelf::{AvailableRow, InstalledRow, PluginShelfView, SourceRow};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let many: Vec<String> = (1..=12).map(|n| format!("site-{n}.example.org")).collect();
    let installed = |name: &str, sites: &[String], update: Option<&str>| InstalledRow {
        id: name.to_lowercase(),
        name: name.into(),
        version: "1.0.0".into(),
        from: "From Example Plugins".into(),
        on: Some(true),
        update: update.map(Into::into),
        sites: sites.to_vec(),
        update_adds: update.map(|_| many[1..2].to_vec()).unwrap_or_default(),
        ..InstalledRow::default()
    };
    let available = |name: &str, sites: &[String]| AvailableRow {
        id: name.to_lowercase(),
        name: name.into(),
        version: "2.1.0".into(),
        source_name: "Example Plugins".into(),
        description: "Shows something useful.".into(),
        sites: sites.to_vec(),
        ..AvailableRow::default()
    };
    let view = PluginShelfView {
        installed: vec![
            installed("Compass", &[], None),
            installed("Town Maps", &many[..1], Some("1.1.0")),
        ],
        sources: vec![SourceRow {
            url: "https://example.org/plugins.json".into(),
            name: "Example Plugins".into(),
            plugins: 4,
            error: None,
        }],
        available: vec![available("Price Check", &many), available("Clock", &[])],
        can_browse: true,
        ..PluginShelfView::default()
    };
    for screen in [(1920.0, 1080.0), (800.0, 600.0)] {
        let mut h = Harness::with_built_in_art();
        h.screen = screen;
        h.ui.front_door = Some(crate::screens::sign_in::view(Vec::new()));
        h.ui.worlds.plugins = Some(view.clone());
        h.ui.worlds.plugins_open = true;
        let art = Arc::clone(&h.ui.art);
        h.move_to(4.0, 4.0);
        settle(&mut h, &GameState::default());
        write(&dir.join(format!("plugins-{}.png", screen.0)), &h, &art);
    }
}

/// The Data Files screen on a first run, while it scans, and with every set, some and odd ones
/// found, into `<PYREAL_UI_SHOTS>/data-files-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_data_files_screen_for_a_person_to_look_at() {
    use pyreal_horizon::front_door::{DatsMark as Mark, DatsRow, DatsView};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let row = |mark, place: &str, note: &str| DatsRow {
        mark,
        place: (!place.is_empty()).then(|| place.to_owned()),
        note: (!note.is_empty()).then(|| note.to_owned()),
    };
    let own = "ClassicDereth (2005)/Classic Dereth - Portal and Cell 1.0";
    let missing = || row(Mark::Missing, "", "");
    let eor = || row(Mark::Found, "End of Retail", "");
    let found = [
        eor(),
        row(Mark::Found, "2005", ""),
        row(Mark::Found, own, ""),
        row(Mark::Found, "1999", ""),
    ];
    let odd = [
        row(
            Mark::Found,
            "End of Retail (2 copies found, using this one)",
            "",
        ),
        row(
            Mark::Modified,
            "2005",
            "These files have been changed. Some servers may refuse them.",
        ),
        row(
            Mark::WrongVersion,
            "ClassicDereth",
            "This is version 1.1. Seedsow and Snowreap use version 1.0.",
        ),
        missing(),
    ];
    let looking = [
        eor(),
        row(Mark::Found, "2005", ""),
        row(Mark::Checking, own, ""),
        row(Mark::Looking, "", ""),
    ];
    for (name, sets, ready, scanning, folder) in [
        ("first", Default::default(), false, None, None),
        (
            "scanning",
            looking,
            true,
            Some((6, 10)),
            Some("/Games/Data"),
        ),
        ("all", found, true, None, Some("/Games/Data")),
        (
            "some",
            [eor(), missing(), missing(), missing()],
            true,
            None,
            Some("/Games/Data"),
        ),
        (
            "none",
            [missing(), missing(), missing(), missing()],
            false,
            None,
            Some("/Games/Data"),
        ),
        ("odd", odd, true, None, Some("/Games/Data")),
    ] {
        let mut h = Harness::with_built_in_art();
        h.screen = (1280.0, 800.0);
        let mut view = crate::screens::sign_in::view(Vec::new());
        view.can_browse = true;
        view.dats = DatsView {
            folder: folder.map(str::to_owned),
            ready,
            scanning,
            scanned: true,
            sets,
            ..DatsView::default()
        };
        h.ui.front_door = Some(view);
        h.ui.worlds.dats_open = true;
        let art = Arc::clone(&h.ui.art);
        h.move_to(4.0, 4.0);
        settle(&mut h, &GameState::default());
        write(&dir.join(format!("data-files-{name}.png")), &h, &art);
    }
}

/// The sign-in for a world with three accounts kept, with their list closed and open, and the
/// question its minus asks, into `<PYREAL_UI_SHOTS>/sign-in-{accounts,accounts-open,remove-account}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_sign_in_with_several_accounts_for_a_person_to_look_at() {
    use crate::screens::sign_in::{control, kept, view};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut h = Harness::with_built_in_art();
    h.ui.front_door = Some(view(vec![
        kept("admin", true),
        kept("alt", true),
        kept("wren", false),
    ]));
    let art = Arc::clone(&h.ui.art);
    h.move_to(4.0, 4.0);
    settle(&mut h, &GameState::default());
    write(&dir.join("sign-in-accounts.png"), &h, &art);
    let open = control(&h, pyreal_horizon::ui::worlds::KEPT_ACCOUNTS).expect("the list's arrow");
    h.move_to(open.x + open.w / 2.0, open.y + open.h / 2.0);
    h.frame(&GameState::default());
    h.press();
    h.frame(&GameState::default());
    h.release();
    h.frame(&GameState::default());
    let alt = control(&h, "account alt").expect("alt's row");
    h.move_to(alt.x + alt.w / 2.0, alt.y + alt.h / 2.0);
    settle(&mut h, &GameState::default());
    write(&dir.join("sign-in-accounts-open.png"), &h, &art);
    let remove = control(&h, "remove alt").expect("alt's minus");
    h.move_to(remove.x + remove.w / 2.0, remove.y + remove.h / 2.0);
    h.frame(&GameState::default());
    h.press();
    h.frame(&GameState::default());
    h.release();
    h.move_to(4.0, 4.0);
    settle(&mut h, &GameState::default());
    write(&dir.join("sign-in-remove-account.png"), &h, &art);
}

/// Play Several in the front door (characters ticked, a world that allows one at a time, clients
/// starting, one held) over four clients in the Clients list, and the list with one client.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_play_several_and_the_clients_list_for_a_person_to_look_at() {
    use crate::screens::play_several::{at_play_several, four, view};
    use pyreal_horizon::clients::{ClientRow, ClientsView};
    use pyreal_horizon::front_door::{CharacterRow, SeveralView};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let deny = "This server allows you to log in with only one character at a time.";
    let character = |world: &str, account: &str, name: &str, note: Option<&str>| CharacterRow {
        world_slug: world.to_lowercase(),
        world: world.into(),
        account: account.into(),
        name: name.into(),
        note: note.map(str::to_owned),
        world_in_use: false,
    };
    let characters = vec![
        character("Leafcull", "thistle1", "Aldric Thistledown", None),
        character("Leafcull", "thistle2", "Mira Thistledown", None),
        character("Leafcull", "thistle3", "Borin", None),
        character("Leafcull", "thistle4", "Kaelis Thistledown", None),
        character("Levistras", "lev1", "Hamar", Some(deny)),
        character("Levistras", "lev2", "Eda", Some(deny)),
    ];
    let mut v = view(characters, four());
    v.several = SeveralView {
        checking: false,
        // Play pressed with these four ticked: Aldric started at once, Mira and Hamar wait their
        // turns, and Eda is held by her world's rule.
        starting: vec!["Mira Thistledown".into(), "Hamar".into()],
        held: vec![("Eda".into(), deny.into())],
    };
    let mut h = at_play_several(v.clone());
    for name in ["Aldric Thistledown", "Mira Thistledown", "Hamar", "Eda"] {
        let tick =
            h.ui.worlds
                .several_drawn
                .controls
                .iter()
                .find(|(n, _)| n == &format!("select {name}"))
                .map(|(_, r)| *r)
                .expect("a row");
        h.move_to(tick.x + 4.0, tick.y + 4.0);
        h.frame(&GameState::default());
        h.press();
        h.frame(&GameState::default());
        h.release();
        h.frame(&GameState::default());
    }
    h.move_to(1000.0, 60.0);
    let art = Arc::clone(&h.ui.art);
    settle(&mut h, &GameState::default());
    write(&dir.join("play-several-four-clients.png"), &h, &art);

    let mut alone = view(
        v.characters.clone(),
        ClientsView {
            rows: vec![ClientRow {
                pid: 7,
                this_client: true,
                ..ClientRow::default()
            }],
            background_low_power: true,
        },
    );
    alone.several = SeveralView::default();
    let mut h = at_play_several(alone);
    h.move_to(1000.0, 60.0);
    settle(&mut h, &GameState::default());
    write(&dir.join("play-several-alone.png"), &h, &art);
}

/// The weakness table's row in the interface: the selected monster's tooltip over the target bar,
/// and the line on the Journal's Spawns tab above the player's own blows, into
/// `<PYREAL_UI_SHOTS>/weakness-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_weakness_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::{Relation, Target};
    use pyreal_horizon::ui::monsters::{Kind, Monster, Place, Tally};
    use pyreal_horizon::ui::panels::JournalTab;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let wall = 1_763_380_800;
    let prowler_id = ObjectId(0x8000_0101);
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        wall,
        coords: Some((40.8, 33.5)),
        target: Some(Target {
            id: prowler_id,
            name: "Drudge Prowler".into(),
            relation: Relation::Hostile,
            health: Some(0.62),
            level: Some(12),
            ..Target::default()
        }),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    // The selected monster's tooltip.
    h.ui.hud.target_weakness = Some((prowler_id, "Weak to fire and cold.".into()));
    h.move_to(1000.0, 70.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("weakness-target-tooltip.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(560.0, 0.0, 900.0, 220.0)),
    );
    h.ui.hud.target_weakness = Some((
        prowler_id,
        "Weak to fire. Learned from your own fights.".into(),
    ));
    settle(&mut h, &state);
    write_part(
        &dir.join("weakness-target-tooltip-learned.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(560.0, 0.0, 900.0, 220.0)),
    );
    // The Spawns tab.
    h.move_to(0.0, 0.0);
    let tally = |kind, hits, total, highest| Tally {
        kind,
        hits,
        total,
        highest,
    };
    let prowler = Monster {
        name: "Drudge Prowler".into(),
        first_seen: wall - 3 * 86_400,
        last_seen: wall,
        seen: 41,
        places: vec![Place {
            ns: 40.8,
            ew: 33.5,
            dungeon: None,
            times: 28,
            last: wall,
        }],
        kills: 37,
        paid_kills: 35,
        kill_xp: 35_000,
        kill_seconds: 147.0,
        timed_kills: 35,
        dealt: vec![
            tally(Kind::Slash, 120, 1_680, 31),
            tally(Kind::Fire, 40, 880, 38),
            tally(Kind::Cold, 12, 180, 27),
        ],
        taken: vec![tally(Kind::Bludgeon, 61, 366, 14)],
        your_blows: 120,
        it_evaded: 20,
        its_blows: 88,
        you_evaded: 25,
        ..Monster::default()
    };
    h.ui.windows
        .monsters
        .by_name
        .insert("drudge prowler".into(), prowler);
    h.ui.windows.open(WindowId::Journal, 0.0);
    h.ui.windows.show_journal_tab(JournalTab::Spawns);
    h.ui.windows.choose_monster("Drudge Prowler");
    h.ui.windows
        .set_monster_weakness("Drudge Prowler", Some("Weak to fire and cold.".into()));
    settle(&mut h, &state);
    let rect =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Journal)
            .map(|(_, r)| r);
    write_part(&dir.join("weakness-spawns-tab.png"), &h, &art, rect);
}

/// Not a claim: the bars centred across the screen (the parameter bar, the selection's bar, the
/// stance, the hotbars and the EXP bar) at the common screen sizes, in peace and in a melee
/// stance with a creature selected, in HUD Layout with their outlines, and in HUD Layout made 1.4
/// times as large, each with a cyan line down the screen's middle, into
/// `<PYREAL_UI_SHOTS>/centred-<w>x<h>-<scale>-{peace,melee,layout,larger}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_centred_hud_bars_for_a_person_to_look_at() {
    use pyreal_horizon::draw::{Quad, Rect};
    use pyreal_horizon::ui::game::{Relation, Target};
    use pyreal_horizon::ui::layout::Placement;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let middle = |h: &mut Harness| {
        let (sw, sh) = h.screen;
        h.list.quads.push(Quad {
            tex: None,
            dst: Rect::new((sw / 2.0).floor(), 0.0, 1.0, sh),
            src: Rect::default(),
            colour: 0xFF00_E0FF,
            clip: None,
            turn: 0.0,
            depth: None,
            stretched: false,
            grey: 0.0,
        });
    };
    for (screen, step) in [
        ((1280.0, 720.0), 1.0),
        ((1920.0, 1080.0), 1.0),
        ((2560.0, 1440.0), 1.5),
        ((3840.0, 2160.0), 2.0),
    ] {
        let mut state = GameState::preview();
        state.in_world = true;
        state.target = Some(Target {
            id: ObjectId(2),
            name: "Drudge Skulker".into(),
            relation: Relation::Hostile,
            health: Some(0.6),
            level: Some(12),
            ..Default::default()
        });
        let mut h = Harness::with_built_in_art();
        h.ui.options.scale = Some(step);
        h.screen = screen;
        let art = h.ui.art.clone();
        let name = |what: &str| format!("centred-{}x{}-{step}-{what}.png", screen.0, screen.1);
        for (mode, what) in [(1, "peace"), (2, "melee")] {
            state.combat_mode = mode;
            settle(&mut h, &state);
            middle(&mut h);
            write(&dir.join(name(what)), &h, &art);
        }
        state.combat_mode = 1;
        h.ui.windows.open(WindowId::Layout, h.ui.time);
        settle(&mut h, &state);
        middle(&mut h);
        write(&dir.join(name("layout")), &h, &art);
        for bar in ["parameter", "target", "stance", "hotbars", "exp"] {
            h.ui.hud.layout.placements.insert(
                bar.into(),
                Placement {
                    scale: 1.4,
                    ..Placement::default()
                },
            );
        }
        settle(&mut h, &state);
        middle(&mut h);
        write(&dir.join(name("larger")), &h, &art);
    }
}

/// Not a claim: the Item Actions group of the Key Bindings page, and an item's menu with keys set
/// for its rows, into `<PYREAL_UI_SHOTS>/item-actions.png` and `item-menu-keys.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_item_action_keys_for_a_person_to_look_at() {
    use pyreal_client_contract::actions::pyreal as own;
    use pyreal_horizon::ui::game::{
        Item, KeyBindingsView, KeyRow, Skill, ITEM_ACTIONS, KEY_GROUPS,
    };
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let group = KEY_GROUPS.iter().position(|g| *g == ITEM_ACTIONS).unwrap();
    let row = |action: u32, group: usize, caption: &str, key: &str| KeyRow {
        map: 0,
        action,
        group,
        caption: caption.into(),
        keys: (!key.is_empty())
            .then(|| key.to_owned())
            .into_iter()
            .collect(),
        changed: !key.is_empty(),
    };
    let rows = [
        (own::ITEM_SELL, "Sell", "Ctrl+L"),
        (own::ITEM_SALVAGE, "Salvage", "Ctrl+G"),
        (own::ITEM_EQUIP, "Equip or Unequip", "Ctrl+E"),
        (own::ITEM_TAKE_OR_PUT, "Take or Put in Chest", ""),
        (own::ITEM_SORT_INTO, "Sort Into Pack", ""),
        (own::ITEM_COUNT, "Count on Screen", ""),
        (own::ITEM_PASTE, "Paste to Chat", ""),
    ]
    .into_iter()
    .map(|(a, caption, key)| row(a.0, group, caption, key))
    .collect();
    let item = |id: u32, name: &str, wcid: u32, worn: u32| Item {
        id: ObjectId(id),
        name: name.into(),
        stack: Some(1),
        wcid,
        equip_locations: worn,
        ..Item::default()
    };
    let ust = pyreal_horizon::ui::panels::pad_items::UST;
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: vec![
            item(0x8000_0401, "Bronze Helm", 1, 1),
            item(0x8000_0402, "Ust", ust, 0),
        ],
        skills: vec![Skill {
            name: "Salvaging".into(),
            training: 2,
            ..Skill::default()
        }],
        key_bindings: Some(KeyBindingsView {
            rows,
            ..KeyBindingsView::default()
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
        screen: (W as f32, H as f32),
    };
    let settle = |h: &mut Harness, state: &GameState| {
        for _ in 0..30 {
            h.frame(state);
        }
    };
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = pyreal_horizon::ui::panels::options::tab::KEYS;
    settle(&mut h, &state);
    let at = |h: &Harness, id| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map(|(_, r)| r)
    };
    write_part(
        &dir.join("item-actions.png"),
        &h,
        &art,
        at(&h, WindowId::Options),
    );
    h.ui.windows.close(WindowId::Options);
    state.shop = Some(pyreal_client_contract::view::ShopView {
        open: true,
        sell_mode: true,
        ..Default::default()
    });
    h.ui.windows.open(WindowId::Vendor, 0.0);
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, &state);
    let inventory = at(&h, WindowId::Inventory).expect("the inventory");
    h.ui.windows.item_menu = Some(pyreal_horizon::ui::panels::pad_items::ItemMenu {
        item: state.pack[0].clone(),
        at: pyreal_horizon::draw::Rect::new(inventory.x + 90.0, inventory.y + 80.0, 1.0, 1.0),
        world: false,
        window: Some(WindowId::Inventory),
    });
    settle(&mut h, &state);
    write_part(&dir.join("item-menu-keys.png"), &h, &art, Some(inventory));
}

/// Not a claim: the Character and System menus open with each entry's key, and the Interface
/// tab's General section with the Automations tooltip, into
/// `<PYREAL_UI_SHOTS>/character-menu.png`, `system-menu.png`, `interface-general.png` and
/// `interface-general-tip.png`. Automation is bound to Ctrl+A for the picture; it has no key by
/// default.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_character_menu_and_the_general_settings_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::{KeyBindingsView, KeyRow};
    use pyreal_horizon::ui::hud::window_key_action;
    use pyreal_horizon::ui::panels::options::RYNTHSUITE_CAPTION;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let row = |action: u32, keys: &[&str]| KeyRow {
        map: 0,
        action,
        group: 0,
        caption: String::new(),
        keys: keys.iter().map(|k| (*k).to_owned()).collect(),
        changed: false,
    };
    let window = |w| window_key_action(w).expect("the window has a key");
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        key_bindings: Some(KeyBindingsView {
            rows: vec![
                row(window(WindowId::Character), &["C"]),
                row(window(WindowId::Inventory), &["I"]),
            ],
            ..KeyBindingsView::default()
        }),
        ..GameState::default()
    };
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                rynthsuite: true,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let settle = |h: &mut Harness| {
        for _ in 0..30 {
            h.frame(&state);
        }
    };
    settle(&mut h);
    // Each menu, opened from its button, found by its tooltip along the bar.
    let bar_y = H as f32 - 14.0 - 24.0;
    let corner = pyreal_horizon::draw::Rect::new(W as f32 - 520.0, H as f32 - 360.0, 520.0, 360.0);
    for (button, file) in [
        ("Character", "character-menu.png"),
        ("System", "system-menu.png"),
    ] {
        let mut x = 1500.0;
        while x < 1910.0 {
            h.move_to(x, bar_y);
            h.frame(&state);
            h.frame(&state);
            if h.ui
                .hud
                .shown_tip()
                .is_some_and(|(t, _)| t.starts_with(button))
            {
                break;
            }
            x += 4.0;
        }
        h.move_to(x + 8.0, bar_y);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        // The pointer off the menu, so no tooltip covers its keys.
        h.move_to(x - 300.0, bar_y - 300.0);
        settle(&mut h);
        write_part(&dir.join(file), &h, &art, Some(corner));
        h.move_to(0.0, 0.0);
        h.press();
        h.frame(&state);
        h.release();
        settle(&mut h);
    }

    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = pyreal_horizon::ui::panels::options::tab::INTERFACE;
    settle(&mut h);
    let part = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Options)
            .map(|(_, r)| {
                pyreal_horizon::draw::Rect::new(r.x - 16.0, r.y - 16.0, r.w + 32.0, r.h + 32.0)
            })
    };
    write_part(&dir.join("interface-general.png"), &h, &art, part(&h));
    let tab = h.ui.windows.options_page.tab;
    for _ in 0..200 {
        let list = h.ui.windows.options_page.control("list").expect("the list");
        if let Some(r) = h.ui.windows.options_page.control(RYNTHSUITE_CAPTION) {
            if r.bottom() <= list.bottom() {
                break;
            }
        }
        h.ui.windows.options_page.scroll[tab] += 20.0;
        h.frame(&state);
    }
    let r =
        h.ui.windows
            .options_page
            .control(RYNTHSUITE_CAPTION)
            .expect("the box");
    // Over the row's caption, left of its box.
    h.move_to(r.x - 200.0, r.y + r.h / 2.0);
    settle(&mut h);
    write(&dir.join("interface-general-tip.png"), &h, &art);
}

#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_spell_dragged_from_the_spellbook_in_peace_for_a_person_to_look_at() {
    use pyreal_client_contract::view::SpellExamineView;
    use pyreal_horizon::ui::game::Spell;
    use pyreal_horizon::ui::kit::BODY_TOP;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: pyreal_client_contract::combat_mode::NONCOMBAT,
        spells: vec![Spell {
            charge: None,
            id: 7,
            name: "Flame Bolt I".into(),
            school: 1,
            level: 1,
            ac_icon: 0,
            icon_power: 0,
            bitfield: 0,
            topic: None,
        }],
        spell_tabs: vec![Vec::new()],
        spell_detail: Some((
            7,
            SpellExamineView {
                name: "Flame Bolt I".into(),
                school: 1,
                ..SpellExamineView::default()
            },
        )),
        ..GameState::default()
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::Actions, 0.0);
    settle(&mut h, &state);
    let (x, y) =
        h.ui.windows
            .state(WindowId::Actions)
            .pos
            .expect("the spellbook was drawn");
    let ((w, wh), _) = WindowId::Actions.geometry();
    let body =
        pyreal_horizon::draw::Rect::new(x + 12.0, y + BODY_TOP, w - 24.0, wh - BODY_TOP - 10.0);
    let list = pyreal_horizon::ui::panels::spell_list_rect(body, 1.0);
    // Flame Bolt pressed in the list and carried down to just over the shortcut bar.
    let (to_x, to_y) = (W as f32 / 2.0 - 200.0, H as f32 - 112.0);
    h.move_to(list.x + 60.0, list.y + 20.0);
    h.press();
    h.frame(&state);
    for step in 1..=10 {
        let t = step as f32 / 10.0;
        h.move_to(
            list.x + 60.0 + (to_x - list.x - 60.0) * t,
            list.y + 20.0 + (to_y - list.y - 20.0) * t,
        );
        h.frame(&state);
    }
    write(&dir.join("spell-drag-peace.png"), &h, &art);
}

/// Not a claim: the hotbars in the magic stance, the spell bar over the shortcut bar, with the
/// spells' and items' own icons from `PYREAL_MAP_DATS`, into `<PYREAL_UI_SHOTS>/spell-bar.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS and PYREAL_MAP_DATS"]
fn draw_the_spell_bar_over_the_shortcut_bar_for_a_person_to_look_at() {
    use pyreal_assets::tables::{SpellComponentTable, SpellTable};
    use pyreal_assets::Decode as _;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::{Shortcut, Spell};
    use pyreal_primitives::asset::AssetSource as _;
    use pyreal_primitives::{DataId, ObjectId};
    let env = |k| std::env::var_os(k).filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let store =
        pyreal_dat::RetailDatStore::open_dir(Path::new(&dats)).expect("the data files open");
    let sid = DataId(0x0E00_000E);
    let table = SpellTable::decode_payload(sid, &store.read(sid).expect("the spell table"))
        .expect("the spell table decodes");
    let cid = DataId(0x0E00_000F);
    let comps =
        SpellComponentTable::decode_payload(cid, &store.read(cid).expect("the component table"))
            .expect("the component table decodes");
    let names = [
        "Flame Bolt VI",
        "Frost Bolt VI",
        "Lightning Bolt VI",
        "Acid Stream VI",
        "Heal Self VI",
        "Revitalize Self VI",
        "Mana Boost Self VI",
        "Strength Self VI",
        "Invulnerability Self VI",
        "Impregnability Self VI",
        "Fire Vulnerability Other VI",
        "Imperil Other VI",
    ];
    let spells: Vec<Spell> = names
        .iter()
        .filter_map(|n| table.spells.iter().find(|(_, b)| b.name == *n))
        .map(|(id, b)| Spell {
            charge: None,
            id: *id,
            name: b.name.clone(),
            school: b.school,
            level: 6,
            ac_icon: b.icon,
            icon_power: pyreal_rules::magic::scarab_power_level(
                pyreal_client_contract::spellbook::power_component(b.raw_comps[0], b.comp_key),
            ),
            bitfield: b.bitfield,
            topic: None,
        })
        .collect();
    let shortcuts: Vec<Shortcut> = comps
        .components
        .values()
        .filter(|c| c.icon != 0)
        .step_by(7)
        .take(8)
        .zip(0u32..)
        .map(|(c, i)| Shortcut {
            index: i,
            name: c.name.clone(),
            object: Some(ObjectId(0x5000_0000 + i)),
            spell: None,
            ac_icon: Some(c.icon),
            cooldown: None,
            look: None,
        })
        .collect();
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)));
    art.set_ac_store(Arc::new(store));
    // `PYREAL_SPELL_ROWS`: the spell bar's rows (default one).
    let spell_rows = std::env::var("PYREAL_SPELL_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                spell_rows,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        spell_tabs: std::iter::once(spells.iter().map(|s| s.id).collect())
            .chain(std::iter::repeat_n(Vec::new(), 7))
            .collect(),
        spells,
        shortcuts,
        ..GameState::default()
    };
    h.move_to(10.0, 10.0);
    settle(&mut h, &state);
    let name = std::env::var("PYREAL_UI_NAME").unwrap_or_else(|_| "spell-bar".into());
    write(&dir.join(format!("{name}.png")), &h, &art);
    // `PYREAL_UI_FRAMES`: that many more pictures a tenth of a second apart, for the glint.
    let frames = std::env::var("PYREAL_UI_FRAMES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    for n in 0..frames {
        for _ in 0..6 {
            h.frame(&state);
        }
        write(&dir.join(format!("{name}-{n:03}.png")), &h, &art);
    }
}

/// Not a claim: the quest tracker on the HUD with nine rows (timers ready and waiting, a
/// contract's progress, long names and the rent owed) at 100, 150 and 200%, into
/// `<PYREAL_UI_SHOTS>/quest-tracker-<scale>.png`, with the pointer on a row
/// `quest-tracker-<scale>-hover.png`, and three rows alone `quest-tracker-few.png`.
/// `PYREAL_UI_TRACKER_XP` shows the Experience Tracker under it; `PYREAL_UI_SCHEME` names a
/// colour scheme by its settings word; `PYREAL_UI_TRACKER_SHOTS` lists the pictures to draw by
/// name (`100,few`), for a `PYREAL_UI_BACKDROP` of one size. `PYREAL_UI_TRACKER_EFFECTS` puts
/// eighteen beneficial effects in force with their list open beside the tracker, their icons from
/// the data folder `PYREAL_UI_HUD_DATS` when given. `PYREAL_UI_TRACKER_ALL` adds the waypoint
/// card over it and Item Counts under it, every HUD card at once.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_quest_tracker_for_a_person_to_look_at() {
    use pyreal_client_contract::journal::QuestTimerView;
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::options::HorizonOptions;
    use pyreal_horizon::ui::panels::tracker::Pin;
    use pyreal_horizon::ui::scheme::ColourScheme;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        level: 60,
        total_xp: 1_000_000,
        xp_this: Some(40_000),
        xp_next: Some(100_000),
        ..GameState::default()
    };
    tracker_state(&mut state);
    let effects = std::env::var_os("PYREAL_UI_TRACKER_EFFECTS").is_some();
    if effects {
        state.effects = [
            ("Perseverance", None),
            ("Inner Calm", None),
            ("Hastening", None),
            ("Might of the Lugians", None),
            ("Mind Blossom", None),
            ("Aura of Spirit Drinker Self VIII", Some(2_400.0)),
            ("Society Initiate's Blessing", None),
            ("Two Handed Combat Mastery Self VII", Some(1_650.0)),
            ("Void Magic Mastery Self VII", Some(52.0)),
            ("Dual Wield Mastery Self VII", Some(1_200.0)),
            ("Shield Mastery Self V", Some(900.0)),
            ("Summoning Mastery Self VII", Some(3_000.0)),
            ("Strength Self VII", Some(3_100.0)),
            ("Endurance Self VII", Some(3_200.0)),
            ("Coordination Self VII", Some(3_300.0)),
            ("Quickness Self VII", Some(3_400.0)),
            ("Focus Self VII", Some(3_500.0)),
            ("Willpower Self VII", Some(3_600.0)),
        ]
        .into_iter()
        .map(|(name, remaining)| pyreal_horizon::ui::game::Effect {
            spell: 0,
            layered: 0,
            name: name.into(),
            ac_icon: 0,
            harmful: false,
            remaining,
            superseded: false,
        })
        .collect();
    }
    if let Some(dats) = std::env::var_os("PYREAL_UI_HUD_DATS") {
        use pyreal_assets::Decode as _;
        use pyreal_horizon::art::AcArt as _;
        use pyreal_primitives::AssetSource as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        let id = pyreal_primitives::DataId(0x0E00_000E);
        let table = pyreal_assets::tables::SpellTable::decode_payload(
            id,
            &store.read(id).expect("the spell table"),
        )
        .expect("the spell table decodes");
        for e in &mut state.effects {
            let found = table
                .spells
                .iter()
                .find(|(_, b)| b.name == e.name)
                .or_else(|| {
                    let word = e.name.split(' ').next().unwrap_or_default();
                    table.spells.iter().find(|(_, b)| b.name.starts_with(word))
                });
            if let Some((spell, b)) = found {
                e.spell = *spell;
                e.ac_icon = b.icon;
            }
        }
        art.set_ac_store(Arc::new(store));
    }
    let quest = |name: &str, title: &str, left: f64| QuestTimerView {
        name: name.into(),
        title: title.into(),
        min_delta: 72_000,
        ready_at: Some(if left > 0.0 {
            1_000.0 + left
        } else {
            f64::NEG_INFINITY
        }),
        ..QuestTimerView::default()
    };
    state.journal.quests.extend([
        quest(
            "ruschkorb",
            "Stipend from the Ruschk Elder of the Frozen Valley Outpost",
            0.0,
        ),
        quest(
            "aerlinthegem",
            "Aerlinthe Island Augmentation Gem",
            19.0 * 3_600.0 + 420.0,
        ),
        quest("gaerlan", "Gaerlan's Citadel", 0.0),
        quest("tuskerguard", "Tusker Guard Hunting", 4.0 * 60.0 + 30.0),
    ]);
    let page = Pin::page(&state.journal.pages[0]).expect("a named page");
    let all = [
        page,
        Pin::Quest("colosseum".into()),
        Pin::Contract(7),
        Pin::Heard("Quest from Ayn Tayan".into()),
        Pin::Quest("ruschkorb".into()),
        Pin::Quest("aerlinthegem".into()),
        Pin::Quest("gaerlan".into()),
        Pin::Quest("tuskerguard".into()),
    ];
    let xp = std::env::var_os("PYREAL_UI_TRACKER_XP").is_some();
    let every = std::env::var_os("PYREAL_UI_TRACKER_ALL").is_some();
    if every {
        state.item_counts = vec![("Healing Kit".into(), 12), ("Mana Potion".into(), 0)];
        state.here = Some((42.0, 33.0));
    }
    // The tracker's width and its margin from the screen's right edge, in layout units.
    const WIDTH_SHOWN: f32 = 276.0;
    let shots: [(&str, (f32, f32), f32, usize); 4] = [
        ("100", (1920.0, 1080.0), 1.0, all.len()),
        ("150", (2880.0, 1620.0), 1.5, all.len()),
        ("200", (3840.0, 2160.0), 2.0, all.len()),
        ("few", (1920.0, 1080.0), 1.0, 3),
    ];
    let only = std::env::var("PYREAL_UI_TRACKER_SHOTS").ok();
    for (name, screen, scale, pins) in shots {
        if only
            .as_deref()
            .is_some_and(|o| !o.split(',').any(|n| n.trim() == name))
        {
            continue;
        }
        let mut s = state.clone();
        if pins < all.len() {
            s.world_services.house = None;
        }
        let mut h = Harness {
            ui: HorizonUi::new(
                Arc::clone(&art),
                HorizonOptions {
                    scale: Some(scale),
                    experience_tracker: xp,
                    item_counts: every,
                    colour_scheme: std::env::var("PYREAL_UI_SCHEME")
                        .ok()
                        .and_then(|w| ColourScheme::from_word(&w))
                        .unwrap_or_default(),
                    ..HorizonOptions::default()
                },
            ),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen,
        };
        h.frame(&s);
        for pin in all.iter().take(pins) {
            h.ui.windows.tracker.pin(pin.clone(), &s);
        }
        if every {
            for name in ["Healing Kit", "Mana Potion"] {
                h.ui.windows
                    .item_counts
                    .add(&pyreal_horizon::ui::game::Item {
                        name: name.into(),
                        ..pyreal_horizon::ui::game::Item::default()
                    });
            }
            h.ui.windows
                .waypoints
                .set(pyreal_horizon::ui::waypoint::Waypoint {
                    ns: 42.1,
                    ew: 33.6,
                    name: Some("Holtburg square".into()),
                });
        }
        h.move_to(0.0, 0.0);
        settle(&mut h, &s);
        let k = h.ui.layout_scale(screen);
        // The beneficial effects' icon, left of the radar: a click lists them.
        if effects {
            h.move_to(screen.0 - 276.0 * k, 60.0 * k);
            h.frame(&s);
            h.press();
            h.frame(&s);
            h.release();
            h.move_to(0.0, 0.0);
            settle(&mut h, &s);
        }
        let left = if effects { 600.0 } else { 40.0 };
        let panel =
            h.ui.hud
                .layout
                .outlines
                .iter()
                .find(|(n, _)| n == "tracker")
                .map(|(_, r)| *r)
                .expect("the tracker is drawn");
        let bottom =
            h.ui.hud
                .layout
                .outlines
                .iter()
                .filter(|(n, _)| n == "xp-tracker" || n == "tracker" || n == "counts")
                .map(|(_, r)| r.bottom())
                .fold(panel.bottom(), f32::max);
        let part = Rect::new(
            screen.0 - (WIDTH_SHOWN + left) * k,
            0.0,
            (WIDTH_SHOWN + left) * k,
            bottom.max(if effects { 480.0 * k } else { 0.0 }) + 24.0 * k,
        );
        let ui_art = Arc::clone(&h.ui.art);
        write_part(
            &dir.join(format!("quest-tracker-{name}.png")),
            &h,
            &ui_art,
            Some(part),
        );
        if pins < all.len() {
            continue;
        }
        // The pointer on the long name, whose tooltip names it whole.
        let (row, _) = h.ui.windows.tracker.drawn()[4];
        h.move_to(row.x + row.w * 0.5, row.y + row.h * 0.5);
        settle(&mut h, &s);
        let wide = Rect::new(
            screen.0 - (WIDTH_SHOWN + left.max(320.0)) * k,
            0.0,
            (WIDTH_SHOWN + left.max(320.0)) * k,
            bottom.max(if effects { 480.0 * k } else { 0.0 }) + 80.0 * k,
        );
        write_part(
            &dir.join(format!("quest-tracker-{name}-hover.png")),
            &h,
            &ui_art,
            Some(wide),
        );
    }
}

/// Not a claim: the administrator's commands in the examine window, on a locked chest and on a
/// wand, with a button's tooltip and with the box asking before a delete, into
/// `<PYREAL_UI_SHOTS>/examine-admin-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_admin_commands_in_the_examine_window_for_a_person_to_look_at() {
    use pyreal_client_model::cmd::admin::{Examinee, ItemFacts};
    use pyreal_horizon::ui::game::{ExaminePane, Examined};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let id = ObjectId(0x8000_0042);
    let chest = ItemFacts {
        locked: true,
        ..ItemFacts::default()
    };
    let rows = |pairs: &[(&str, &str)]| -> Vec<(String, String, u8)> {
        pairs
            .iter()
            .map(|(l, v)| ((*l).to_owned(), (*v).to_owned(), 0))
            .collect()
    };
    let monster = rows(&[
        ("Strength", "120"),
        ("Endurance", "110"),
        ("Health", "180/180"),
    ]);
    let person = rows(&[
        ("Strength", "200"),
        ("Endurance", "190"),
        ("Health", "250/250"),
    ]);
    let item = |f: ItemFacts| (ExaminePane::Item, Examinee::Item(f), Vec::new());
    let wand = ItemFacts {
        carried: true,
        mana: true,
        spells: true,
        levels: true,
        ..ItemFacts::default()
    };
    let chest = item(chest);
    let wand = item(wand);
    let drudge = (
        ExaminePane::Creature,
        Examinee::Creature { attackable: true },
        monster,
    );
    let alba = (
        ExaminePane::Character,
        Examinee::Player {
            name: Some("+Sir Alba".into()),
        },
        person,
    );
    for (name, title, (pane, examinee, stats), run, tip, click) in [
        (
            "examine-admin-chest.png",
            "Locked Chest",
            chest,
            "Value: 0\nBurden: 3000\n\nLocked\nThe lock looks very hard to pick (Resistance 400).",
            None,
            None,
        ),
        (
            "examine-admin-wand.png",
            "Frost Wand",
            wand.clone(),
            "Value: 5,000\nBurden: 50\n\nSpells: Frost Bolt VI\n\nMana: 800 / 800.",
            Some("@givemana"),
            None,
        ),
        (
            "examine-admin-delete.png",
            "Frost Wand",
            wand.clone(),
            "Value: 5,000\nBurden: 50\n\nSpells: Frost Bolt VI\n\nMana: 800 / 800.",
            None,
            Some("@delete"),
        ),
        (
            "examine-admin-monster.png",
            "Drudge Skulker",
            drudge,
            "",
            Some("@smite"),
            None,
        ),
        (
            "examine-admin-player.png",
            "+Sir Alba",
            alba,
            "",
            Some("@teleto +Sir Alba"),
            None,
        ),
    ] {
        let mut state = GameState {
            in_world: true,
            name: "Tester".into(),
            is_admin: true,
            examine_opened: true,
            examined: Some(Examined {
                id,
                pane,
                title: title.into(),
                runs: vec![(run.into(), false, 0)],
                rows: stats,
                examinee,
                ..Examined::default()
            }),
            ..GameState::default()
        };
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.frame(&state);
        state.examine_opened = false;
        let mut examine = h.ui.windows.state(WindowId::Examine);
        examine.pos = Some((260.0, 160.0));
        h.ui.windows.set_state(WindowId::Examine, examine);
        settle(&mut h, &state);
        if let Some(line) = click {
            let r =
                h.ui.windows
                    .examine_commands()
                    .iter()
                    .find(|(l, _)| l == line)
                    .map(|(_, r)| *r)
                    .expect("the button");
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            h.press();
            h.frame(&state);
            h.release();
            h.move_to(0.0, 0.0);
            settle(&mut h, &state);
        }
        if let Some(line) = tip {
            let r =
                h.ui.windows
                    .examine_commands()
                    .iter()
                    .find(|(l, _)| l == line)
                    .map(|(_, r)| *r)
                    .expect("the button");
            h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
            settle(&mut h, &state);
        }
        write(&dir.join(name), &h, &art);
    }
}

/// Not a claim: the vendor's stock and the inventory with their search boxes empty and holding
/// words, into `<PYREAL_UI_SHOTS>/filter-*.png`. With `PYREAL_MAP_DATS` the items carry icons from
/// the data files.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_vendor_and_inventory_searches_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ShopRow, ShopView, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::nav::Kind;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = env("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = if dats.join("portal.dat").exists() {
            pyreal_dat::RetailDatStore::open_classic_dir(&dats)
        } else {
            pyreal_dat::RetailDatStore::open_dir(&dats)
        }
        .expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let things = [
        ("Ivory Long Sword", t::MELEE_WEAPON, 0x0600_1355),
        ("Bronze Helm", t::ARMOR, 0x0600_1393),
        ("Black Opal", t::GEM, 0x0600_10E6),
        ("Leather Boots", t::ARMOR, 0x0600_1043),
        ("Healing Kit", t::MISC, 0x0600_1062),
        ("Yew Longbow", t::MISSILE_WEAPON, 0x0600_1036),
        ("Iron Short Sword", t::MELEE_WEAPON, 0x0600_1355),
        ("Bread", t::FOOD, 0x0600_1052),
        ("Copper Ring", t::JEWELRY, 0x0600_10B2),
    ];
    let item = |i: u32, (name, kind, icon): (&str, u32, u32)| Item {
        id: ObjectId(0x8000_0500 + i),
        name: name.into(),
        wcid: 0x500 + i,
        ac_icon: Some(icon),
        stack: Some(1),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let stock: Vec<ShopRow> = (0u32..)
        .zip(things)
        .map(|(i, (name, kind, icon))| ShopRow {
            item: ObjectId(0x8000_0600 + i),
            name: name.into(),
            icon: Some(pyreal_primitives::DataId(icon)),
            amount: -1,
            obj_type: kind,
            max_stack_size: 1,
            price: 25 + 10 * i32::try_from(i).unwrap_or(0),
            ..ShopRow::default()
        })
        .collect();
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        pack: (0u32..).zip(things).map(|(i, x)| item(i, x)).collect(),
        pack_capacity: Some(102),
        shop: Some(ShopView {
            open: true,
            stock,
            total_value: 12_000,
            type_filters: vec![
                ("Weapons", t::MELEE_WEAPON | t::MISSILE_WEAPON),
                ("Armor", t::ARMOR),
            ],
            sell_rate_bits: 1.0f32.to_bits(),
            ..ShopView::default()
        }),
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let window = |h: &Harness, id: WindowId| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map(|(_, r)| r)
    };
    settle(&mut h, &state);
    let r = window(&h, WindowId::Vendor);
    write_part(&dir.join("filter-vendor-empty.png"), &h, &art, r);
    // The vendor's search box, where it has one: words typed into it.
    let search = r.and_then(|r| {
        h.input
            .nav
            .last
            .targets
            .iter()
            .find(|t| t.kind == Kind::Text && r.contains(t.rect.x + 1.0, t.rect.y + 1.0))
            .map(|t| t.rect)
    });
    if let Some(s) = search {
        h.move_to(s.x + 10.0, s.y + s.h / 2.0);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.input.chars = "sword".chars().collect();
        h.frame(&state);
        h.move_to(0.0, 0.0);
        settle(&mut h, &state);
        write_part(&dir.join("filter-vendor-sword.png"), &h, &art, r);
    }
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let state = GameState {
        shop: None,
        ..state
    };
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, &state);
    let r = window(&h, WindowId::Inventory);
    write_part(&dir.join("filter-inventory-empty.png"), &h, &art, r);
    h.ui.windows.pack_search = "sword".into();
    settle(&mut h, &state);
    write_part(&dir.join("filter-inventory-sword.png"), &h, &art, r);
}

/// Not a claim: an instrument that draws the Allegiance window for a person to look at, into
/// `<PYREAL_UI_SHOTS>/`: `allegiance-vassal.png` (a patron with eleven vassals under a monarch),
/// `allegiance-hover.png` (one vassal's facts) and `allegiance-monarch.png` (the monarch with two
/// branches opened), then `allegiance-name.png`, `-edit` and `-refused` (the name and its box).
/// Names and levels are from the local EoR world's test allegiance.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_allegiance_window_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{AllegianceBranchEntry, AllegianceEntry, AllegianceRoster};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    // (name, level, heritage, gender, rank, followers)
    type Row = (&'static str, u32, &'static str, u8, u16, u32);
    let member =
        |id: u32, (name, level, heritage, gender, rank, _): Row, xp: u32| AllegianceEntry {
            id: ObjectId(id),
            name: name.into(),
            full_name: name.into(),
            logged_in: id % 3 == 1,
            rank,
            cp_tithed: xp,
            level,
            heritage: heritage.into(),
            gender,
            loyalty: 80 + (id % 7) as u16 * 20,
            leadership: 60 + (id % 5) as u16 * 25,
            sworn_seconds: (40 + id % 300) * 86_400,
            ..AllegianceEntry::default()
        };
    let list = |first: u32, rows: &[Row]| -> Vec<AllegianceEntry> {
        let n = u32::try_from(rows.len()).expect("a short list");
        (0u32..)
            .zip(rows)
            .map(|(i, r)| member(first + i, *r, 900_000 * (n - i)))
            .collect()
    };
    let hiroshi_vassals: [Row; 11] = [
        ("Akira", 274, "Sho", 2, 5, 15),
        ("Doom Muffin", 270, "Gear Knight", 1, 5, 11),
        ("Leandro Lyrus", 268, "Viamontian", 2, 5, 13),
        ("Loreth of Arwic", 261, "Gear Knight", 1, 4, 8),
        ("Corus", 247, "Gear Knight", 1, 2, 2),
        ("Isys", 243, "Aluvian", 1, 3, 4),
        ("Ormir", 241, "Penumbraen", 1, 2, 3),
        ("Halwen of Rithwic", 220, "Undead", 1, 5, 13),
        ("Tamon Grimwind", 198, "Gharu'ndim", 1, 3, 5),
        ("Jarael", 197, "Aluvian", 1, 5, 20),
        ("Fendor of Underground City", 194, "Sho", 1, 4, 10),
    ];
    let ethangar = member(1, ("+Ethangar", 275, "Aluvian", 1, 10, 500), 0);
    let hiroshi = member(2, ("Hiroshi the Cruel", 275, "Sho", 1, 8, 115), 48_210_334);
    let harness = || Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let window = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Allegiance)
            .map(|(_, r)| r)
            .expect("the window is open")
    };
    let rows = |h: &Harness| {
        let r = window(h);
        let mut rows: Vec<pyreal_horizon::draw::Rect> = h
            .input
            .nav
            .last
            .targets
            .iter()
            .map(|t| t.rect)
            .filter(|t| (t.h - 26.0).abs() < 0.5 && r.contains(t.x + 1.0, t.y + 1.0))
            .collect();
        rows.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
        rows
    };

    // Hiroshi, a patron under the monarch.
    let state = GameState {
        in_world: true,
        name: "Hiroshi the Cruel".into(),
        player_id: Some(ObjectId(2)),
        roster: AllegianceRoster {
            total_members: 501,
            total_vassals: 115,
            own_cp_tithed: 48_210_334,
            subject: Some(hiroshi.clone()),
            player_rank_quality: 8,
            monarch: Some(ethangar.clone()),
            patron: Some(ethangar.clone()),
            vassals: list(10, &hiroshi_vassals),
            ..AllegianceRoster::default()
        },
        ..GameState::default()
    };
    let mut h = harness();
    h.frame(&state);
    h.ui.windows.open(WindowId::Allegiance, 0.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("allegiance-vassal.png"),
        &h,
        &art,
        Some(window(&h)),
    );
    let akira = rows(&h)[1];
    h.move_to(akira.x + akira.w / 2.0, akira.y + akira.h / 2.0);
    settle(&mut h, &state);
    let r = window(&h);
    let wide = pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 360.0, r.h);
    write_part(&dir.join("allegiance-hover.png"), &h, &art, Some(wide));

    // +Ethangar, the monarch, with Hiroshi's branch and Akira's under it opened.
    let mut vassals = list(
        100,
        &[
            ("Hiroshi the Cruel", 275, "Sho", 1, 8, 115),
            ("Ottavia of Lin", 271, "Viamontian", 1, 7, 36),
            ("Kalael Redwood", 270, "Penumbraen", 1, 8, 113),
            ("Krunk of Tufa", 267, "Lugian", 1, 8, 150),
            ("Halael of Fort Tethana", 266, "Penumbraen", 2, 6, 21),
            ("Kiyoshi", 265, "Sho", 1, 1, 0),
            ("Nasrin of Tufa", 263, "Gharu'ndim", 1, 6, 24),
        ],
    );
    let mut under_hiroshi = list(10, &hiroshi_vassals);
    under_hiroshi[0].branch = Some(AllegianceBranchEntry {
        followers: 15,
        vassals: list(
            200,
            &[
                ("Mortis the Bold", 160, "Undead", 1, 3, 4),
                ("Sister Iswyn", 180, "Aluvian", 2, 2, 2),
                ("Not A Mule", 91, "Undead", 1, 1, 0),
            ],
        ),
    });
    vassals[0].branch = Some(AllegianceBranchEntry {
        followers: 115,
        vassals: under_hiroshi,
    });
    let state = GameState {
        in_world: true,
        name: "+Ethangar".into(),
        player_id: Some(ObjectId(1)),
        roster: AllegianceRoster {
            total_members: 501,
            total_vassals: 500,
            subject: Some(ethangar.clone()),
            player_rank_quality: 10,
            monarch: Some(ethangar),
            vassals,
            can_ask_branches: true,
            ..AllegianceRoster::default()
        },
        ..GameState::default()
    };
    let mut h = harness();
    h.frame(&state);
    h.ui.windows.open(WindowId::Allegiance, 0.0);
    settle(&mut h, &state);
    // Open Hiroshi, then Akira, the first row under him, by their markers.
    for (row, depth) in [(1, 0.0), (2, 1.0)] {
        let r = rows(&h)[row];
        h.move_to(r.x + 29.0 + 16.0 * depth, r.y + r.h / 2.0);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
    }
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("allegiance-monarch.png"),
        &h,
        &art,
        Some(window(&h)),
    );

    // The name: as it stands with its button, being changed, and refused.
    let mut state = state;
    state.roster.allegiance_name = "The Wanderers of Dereth".into();
    state.roster.can_name = true;
    settle(&mut h, &state);
    write_part(&dir.join("allegiance-name.png"), &h, &art, Some(window(&h)));
    let r = window(&h);
    h.move_to(
        r.right() - 60.0,
        r.y + pyreal_horizon::ui::kit::BODY_TOP + 19.0,
    );
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(
        &dir.join("allegiance-name-edit.png"),
        &h,
        &art,
        Some(window(&h)),
    );
    state.roster.name_refusal = Some((
        state.roster.allegiance_name.clone(),
        "You may only change your allegiance name once every 24 hours. You may change your \
         allegiance name again in 3 hours."
            .into(),
    ));
    settle(&mut h, &state);
    write_part(
        &dir.join("allegiance-name-refused.png"),
        &h,
        &art,
        Some(window(&h)),
    );
}

/// Not a claim: an instrument that draws a weapons vendor's window, with the interface's own art,
/// into `<PYREAL_UI_SHOTS>/vendor.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_weapons_vendor_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ShopRow, ShopView};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let row = |id: u32, name: &str, price: i32| ShopRow {
        item: pyreal_primitives::ObjectId(id),
        name: name.into(),
        amount: -1,
        obj_type: 0x1,
        max_stack_size: 1,
        price,
        unit_value: price * 10 / 14,
        ..ShopRow::default()
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        shop: Some(ShopView {
            open: true,
            vendor: Some(pyreal_primitives::ObjectId(0x701F_5F97)),
            stock: vec![
                row(0x8000_0401, "Long Sword", 1_400),
                row(0x8000_0402, "Battle Axe", 2_100),
                row(0x8000_0403, "Spear", 980),
                row(0x8000_0404, "Mace", 1_120),
            ],
            total_value: 28_380_617,
            type_filters: vec![("Melee Weapons", 0x1)],
            sell_rate_bits: 1.4f32.to_bits(),
            buy_rate_bits: 1.0f32.to_bits(),
            buy_max_value: Some(1_000_000),
            buys: vec!["Weapons"],
            buys_magic: true,
            ..ShopView::default()
        }),
        ..GameState::default()
    };
    settle(&mut h, &state);
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Vendor)
            .map(|(_, r)| r)
            .expect("the window is open");
    write_part(&dir.join("vendor.png"), &h, &art, Some(r));
    // The terms' tooltip, under the pointer.
    h.move_to(r.x + 230.0, r.y + 40.0);
    settle(&mut h, &state);
    let shown = pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 260.0, r.h);
    write_part(&dir.join("vendor-terms-tip.png"), &h, &art, Some(shown));
    // The Sell tab.
    h.move_to(r.x + 118.0, r.y + 40.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("vendor-sell.png"), &h, &art, Some(r));
    // A general store's long terms, cut short before the purse.
    let mut long = state.clone();
    if let Some(shop) = long.shop.as_mut() {
        shop.buys = vec![
            "Armor",
            "Clothing",
            "Containers",
            "Food",
            "Gems",
            "Jewelry",
            "Weapons",
        ];
        shop.buy_rate_bits = 0.9f32.to_bits();
        shop.buy_max_value = Some(25_000);
    }
    settle(&mut h, &long);
    write_part(&dir.join("vendor-sell-long.png"), &h, &art, Some(r));
}

/// Not a claim: DreamWeave's earned-stamp lines in the log window as the server words them and
/// as Pyreal tells them, into `<PYREAL_UI_SHOTS>/quest-stamps-chat-{server,told}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_dreamweave_s_earned_stamp_lines_for_a_person_to_look_at() {
    use pyreal_horizon::ui::game::ChatLine;
    use pyreal_horizon::ui::panels::dreamweave::quests::CatalogEntry;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let line = |chat_type, text: &str| ChatLine {
        chat_type,
        text: text.into(),
        window: 0,
    };
    let lines = [
        line(13, "You've earned a quest stamp: BreathingDoorAccepted. (Account total: 183)"),
        line(13, "You've earned a quest stamp: BreathingDoorCaptainKill. (Account total: 184)"),
        line(21, "You hit the Door Warden for 84 points of slashing damage!"),
        line(13, "You've earned a quest stamp: BreathingDoorComplete. (Account total: 185)"),
        line(13, "You've earned a quest stamp: OlthoiHunting2. Another character on your account already claimed this quest, so the account total is unchanged. (Account total: 185)"),
    ];
    for (name, world) in [("server", "levistras"), ("told", "dreamweave")] {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        let mut state = GameState {
            in_world: true,
            name: "Tester".into(),
            server_id: Some(world.into()),
            ..GameState::default()
        };
        state.chat_windows = pyreal_horizon::ui::chat::WINDOWS
            .iter()
            .map(|id| pyreal_horizon::ui::game::ChatWindow {
                id: *id,
                filter: pyreal_horizon::ui::chat::default_filter(*id),
                title: None,
            })
            .collect();
        h.frame(&state);
        // The catalog comes after sign-in, which starts the window afresh.
        h.ui.windows.dreamweave.quests.catalog.entries = vec![CatalogEntry {
            id: "Breathing_Door".into(),
            title: "The Breathing Door".into(),
            ..CatalogEntry::default()
        }];
        state.new_chat = lines.to_vec();
        h.frame(&state);
        state.new_chat.clear();
        settle(&mut h, &state);
        let d = h.ui.hud.log.dock;
        let part = pyreal_horizon::draw::Rect::new(d.x - 12.0, d.y - 44.0, d.w + 24.0, d.h + 56.0);
        write_part(
            &dir.join(format!("quest-stamps-chat-{name}.png")),
            &h,
            &art,
            Some(part),
        );
    }
}

/// The Character window's Sets tab, a set being edited with its off-hand Dagger missing, the
/// Attributes tab with all five tabs, and two sets on the shortcut bar with one's tooltip, into
/// `<PYREAL_UI_SHOTS>/sets-*.png`. Set `PYREAL_MAP_DATS` to the retail data files for the items'
/// pictures and `PYREAL_UI_SCALE` to an interface scale.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_equipment_sets_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{CharacterTitles, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::panels::equipment_sets::{Choice, EquipmentSet, Held, SetSlot};
    use pyreal_primitives::ObjectId;
    use pyreal_rules::slots::loc;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |i: u32, name: &str, kind: u32, icon: u32, valid: u32, worn: u32| Item {
        id: ObjectId(0x8000_0600 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        worn,
        equip_locations: valid,
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let sword = item(
        0,
        "Long Sword",
        t::MELEE_WEAPON,
        0x0600_10DA,
        loc::MELEE_WEAPON,
        loc::MELEE_WEAPON,
    );
    let shield = item(
        1,
        "Kite Shield",
        t::ARMOR,
        0x0600_12F7,
        loc::SHIELD,
        loc::SHIELD,
    );
    let dagger = item(
        2,
        "Dagger",
        t::MELEE_WEAPON,
        0x0600_15CB,
        loc::MELEE_WEAPON,
        0,
    );
    let bow = item(
        3,
        "Shortbow",
        t::MISSILE_WEAPON,
        0x0600_1599,
        loc::MISSILE_WEAPON,
        0,
    );
    let arrow = item(
        4,
        "Arrow",
        t::MISSILE_WEAPON,
        0x0600_10E6,
        loc::MISSILE_AMMO,
        0,
    );
    let hauberk = item(
        5,
        "Chainmail Hauberk",
        t::ARMOR,
        0x0600_0FC7,
        loc::CHEST_ARMOR,
        0,
    );
    let ring = item(
        6,
        "Copper Ring",
        t::JEWELRY,
        0x0600_10B2,
        loc::FINGER_WEAR,
        0,
    );
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        equipped: vec![sword.clone(), shield.clone()],
        pack: vec![
            dagger.clone(),
            bow.clone(),
            arrow.clone(),
            hauberk.clone(),
            ring.clone(),
        ],
        pack_capacity: Some(102),
        // A title, so the window has its Titles tab as well.
        titles: CharacterTitles {
            display: 1,
            titles: vec![(1, "Adventurer".into())],
        },
        ..GameState::default()
    };
    let wear = |i: &Item, location: u32| SetSlot {
        location,
        choice: Choice::Wear,
        item: Some(i.id),
        name: i.name.clone(),
    };
    let step: f32 = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32 * step, H as f32 * step),
    };
    h.ui.options.scale = Some(step);
    h.frame(&state);
    let sets = &mut h.ui.windows.equipment_sets;
    sets.add(EquipmentSet::from_worn(
        0x51,
        "Sword and Board",
        &state.equipped,
    ));
    // The second Dagger has been sold: the set still names it.
    let lost = item(
        9,
        "Dagger",
        t::MELEE_WEAPON,
        0x0600_15CB,
        loc::MELEE_WEAPON,
        0,
    );
    sets.add(EquipmentSet {
        id: 0x52,
        name: "Dual Daggers".into(),
        slots: vec![
            wear(&dagger, loc::MELEE_WEAPON),
            wear(&lost, loc::SHIELD),
            SetSlot {
                location: loc::MISSILE_AMMO,
                choice: Choice::TakeOff,
                item: None,
                name: String::new(),
            },
            wear(&hauberk, loc::CHEST_ARMOR),
            SetSlot {
                choice: Choice::Leave,
                ..wear(&ring, loc::FINGER_WEAR_LEFT)
            },
        ],
    });
    let mut archer = EquipmentSet {
        id: 0x53,
        name: "Archer".into(),
        slots: vec![
            wear(&bow, loc::MISSILE_WEAPON),
            wear(&arrow, loc::MISSILE_AMMO),
        ],
    };
    archer.choose_held(Held::OffHand, Choice::TakeOff);
    sets.add(archer);
    let ids = sets.ids();
    h.ui.windows.command_buttons.know_sets(&ids);
    h.ui.windows.show_sets(0.0);
    settle(&mut h, &state);
    let character = |h: &Harness| {
        h.ui.windows
            .rects(step)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Character)
            .map(|(_, r)| r)
            .expect("the Character window")
    };
    let r = character(&h);
    h.ui.windows.equipment_sets.chosen = Some(0x51);
    settle(&mut h, &state);
    write_part(&dir.join("sets-tab.png"), &h, &art, Some(r));
    // The question a set's Delete asks, answered Keep.
    h.ui.windows.equipment_sets.delete_asked = Some(0x53);
    settle(&mut h, &state);
    write_part(
        &dir.join("sets-delete.png"),
        &h,
        &art,
        Some(pyreal_horizon::draw::Rect::new(
            0.0,
            0.0,
            W as f32 * step,
            H as f32 * step,
        )),
    );
    h.ui.windows.equipment_sets.delete_asked = None;
    settle(&mut h, &state);
    // A control's tooltip, the pointer resting on it.
    let hover = |h: &mut Harness, name: &str| {
        let c =
            h.ui.windows
                .equipment_sets
                .controls
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, c)| *c)
                .expect("the control");
        h.move_to(c.x + c.w / 2.0, c.y + c.h / 2.0);
        settle(h, &state);
    };
    // Room right of the window for a tooltip that runs past it.
    let wide = pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 280.0 * step, r.h + 70.0 * step);
    hover(&mut h, "New");
    write_part(&dir.join("sets-tab-tip.png"), &h, &art, Some(wide));
    h.move_to(0.0, 0.0);
    h.ui.windows.equipment_sets.chosen = Some(0x52);
    h.ui.windows.equipment_sets.editing = Some(0x52);
    settle(&mut h, &state);
    write_part(&dir.join("sets-editor.png"), &h, &art, Some(r));
    // The armor, clothing and jewelry rows opened.
    hover(&mut h, "Armor, Clothing and Jewelry");
    h.press();
    h.frame(&state);
    h.release();
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("sets-editor-open.png"), &h, &art, Some(r));
    hover(&mut h, "Off Hand include");
    write_part(&dir.join("sets-editor-tip.png"), &h, &art, Some(wide));
    h.move_to(0.0, 0.0);
    // Round from the last tab to the first.
    h.ui.windows.equipment_sets.editing = None;
    settle(&mut h, &state);
    let snap = h.input.nav.last.clone();
    let bar = snap.tabs_in(snap.layers.len()).expect("the tabs are noted");
    h.input.pad.tab_step = Some((bar, 1));
    settle(&mut h, &state);
    write_part(&dir.join("sets-attributes.png"), &h, &art, Some(r));
    // On the bar, slots 3 and 4, with the first's tooltip.
    h.ui.windows.close(WindowId::Character);
    h.ui.windows
        .place_command_button(&state, 0x51, None, Some(2), &mut Vec::new());
    h.ui.windows
        .place_command_button(&state, 0x52, None, Some(3), &mut Vec::new());
    settle(&mut h, &state);
    let slot =
        h.ui.hud
            .drop_slots
            .iter()
            .find(|(_, s)| *s == 2)
            .map(|(r, _)| *r)
            .expect("slot 3");
    h.move_to(slot.x + slot.w / 2.0, slot.y + slot.h / 2.0);
    settle(&mut h, &state);
    let around = pyreal_horizon::draw::Rect::new(slot.x - 160.0, slot.y - 260.0, 720.0, 330.0);
    write_part(&dir.join("sets-bar.png"), &h, &art, Some(around));
    write(&dir.join("sets-screen.png"), &h, &art);
}

/// Prototype instrument: three looted items with quality-graded modifier lines (colour indices
/// 6 to 9), in the examine window and the hover tooltip, in the Horizon and Throne of Destiny
/// looks, into `<PYREAL_UI_SHOTS>/examine-<item>-<scheme>.png` and `tooltip-<item>-<scheme>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_loot_modifier_grades_for_a_person_to_look_at() {
    use pyreal_client_contract::view::DropTarget;
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::{ExaminePane, Examined, Item, Target};
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_horizon::ui::scheme::ColourScheme;
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    const ME: ObjectId = ObjectId(0x5000_0001);
    const ITEM: ObjectId = ObjectId(0x8000_0040);
    // (text, starts a new block, colour index)
    type Spec = &'static [(&'static str, bool, u8)];
    // The spell line's pieces and their grades.
    type Pieces = &'static [(&'static str, u8)];
    let spells: [Pieces; 3] = [
        &[
            ("Spells: ", 0),
            ("Blood Drinker VII", 6),
            (", ", 0),
            ("Legendary Heavy Weapon Aptitude", 9),
            (", ", 0),
            ("Major Strength", 7),
        ],
        &[
            ("Spells: ", 0),
            ("Impenetrability VII", 6),
            (", ", 0),
            ("Epic Invulnerability", 8),
        ],
        &[
            ("Spells: ", 0),
            ("Strength Self VI", 0),
            (", ", 0),
            ("Minor Focus", 6),
        ],
    ];
    // `PYREAL_GRADES=plain`: every grade left out, as the panels look today.
    let plain = std::env::var("PYREAL_GRADES").is_ok_and(|v| v == "plain");
    // `PYREAL_QUAD_DUMP`: a folder for each picture's quads, where and what they draw.
    let dump = std::env::var_os("PYREAL_QUAD_DUMP").map(std::path::PathBuf::from);
    let dump_quads = |h: &Harness, name: &str, part: Option<Rect>| {
        let Some(d) = &dump else { return };
        std::fs::create_dir_all(d).expect("the dump folder");
        let lines: String = h
            .list
            .quads
            .iter()
            .filter(|q| part.is_none_or(|r| r.contains(q.dst.x, q.dst.y)))
            .map(|q| {
                format!(
                    "{} {} {} {} {} {} {:08X}\n",
                    q.dst.x, q.dst.y, q.dst.w, q.dst.h, q.src.x, q.src.y, q.colour
                )
            })
            .collect();
        std::fs::write(d.join(format!("{name}.quads.txt")), lines).expect("the dump");
    };
    let items: [(&str, &str, Spec); 3] = [
        (
            "tachi",
            "Fire Tachi",
            &[
                ("Value: 9,850", true, 0),
                ("Burden: 120", false, 0),
                ("Skill: Heavy Weapons", true, 0),
                ("Damage: 33 - 66, Fire", false, 7),
                ("Speed: Fast (31)", false, 6),
                ("Bonus to Attack Skill: +18%", false, 8),
                ("Bonus to Melee Defense: +20%", false, 9),
                ("Bonus to Missile Defense: +3%", false, 7),
                ("Wield requirement: Heavy Weapons 420", true, 0),
                (
                    "Spells: Blood Drinker VII, Legendary Heavy Weapon Aptitude, Major Strength",
                    true,
                    0,
                ),
                ("Spellcraft: 324", true, 0),
                ("Mana: 1,600 / 1,600", false, 0),
                ("Workmanship: Superb (9)", true, 7),
            ],
        ),
        (
            "sedgemail",
            "Sedgemail Leather Coat",
            &[
                ("Armor Level: 304", true, 9),
                ("Slashing: Above Average (1.4)", false, 0),
                ("Fire: Excellent (1.92)", false, 8),
                ("Cold: Average (1.0)", false, 0),
                ("Set: Defender's Set", true, 0),
                ("Crit Damage Resist Rating: 2", true, 9),
                ("Wield requirement: Level 180", true, 0),
                ("Spells: Impenetrability VII, Epic Invulnerability", true, 0),
                ("Workmanship: Fine (7)", true, 0),
            ],
        ),
        (
            "wand",
            "Silver Wand",
            &[
                ("Bonus to Mana Conversion: +8%", true, 6),
                ("Damage bonus for War Magic: +5%", false, 0),
                ("Bonus to Melee Defense: +11%", false, 6),
                ("Wield requirement: War Magic 310", true, 0),
                ("Spells: Strength Self VI, Minor Focus", true, 0),
            ],
        ),
    ];
    for scheme in [ColourScheme::Horizon, ColourScheme::ThroneOfDestiny] {
        for ((word, title, spec), pieces) in items.iter().zip(spells) {
            let detail = Examined {
                id: ITEM,
                pane: ExaminePane::Item,
                title: (*title).into(),
                runs: spec
                    .iter()
                    .enumerate()
                    .map(|(i, (t, new, c))| {
                        ((*t).into(), i == 0 || !new, if plain { 0 } else { *c })
                    })
                    .collect(),
                pieces: if plain {
                    Vec::new()
                } else {
                    vec![pieces.iter().map(|(t, c)| ((*t).into(), *c)).collect()]
                },
                ..Examined::default()
            };
            let item = Item {
                id: ITEM,
                name: (*title).into(),
                stack: Some(1),
                ..Item::default()
            };
            let fresh = || {
                let art = Arc::new(
                    Art::new(Arc::new(pyreal_horizon::pieces::Pieces::built_in()))
                        .with_scheme(scheme.scheme()),
                );
                let options = pyreal_horizon::options::HorizonOptions {
                    colour_scheme: scheme,
                    ..Default::default()
                };
                let h = Harness {
                    ui: HorizonUi::new(Arc::clone(&art), options),
                    list: DrawList::default(),
                    input: InputFrame::default(),
                    screen: (W as f32, H as f32),
                };
                (h, art)
            };
            // The examine window.
            let (mut h, art) = fresh();
            let mut state = GameState {
                in_world: true,
                name: "Tester".into(),
                player_id: Some(ME),
                target: Some(Target {
                    id: ITEM,
                    name: (*title).into(),
                    ..Target::default()
                }),
                examined: Some(detail.clone()),
                examine_opened: true,
                ..GameState::default()
            };
            h.frame(&state);
            state.examine_opened = false;
            settle(&mut h, &state);
            let window =
                h.ui.windows
                    .rects(1.0)
                    .into_iter()
                    .find(|(w, _)| *w == WindowId::Examine)
                    .map(|(_, r)| r);
            assert!(window.is_some(), "the examine window is open");
            write_part(
                &dir.join(format!("examine-{word}-{}.png", scheme.word())),
                &h,
                &art,
                window,
            );
            dump_quads(&h, &format!("examine-{word}-{}", scheme.word()), window);
            // The same scrolled to its foot, for a list taller than the window.
            if let Some(r) = window.filter(|_| *word == "tachi") {
                h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
                for _ in 0..10 {
                    h.input.wheel = -10.0;
                    h.frame(&state);
                }
                settle(&mut h, &state);
                write_part(
                    &dir.join(format!("examine-{word}-{}-scrolled.png", scheme.word())),
                    &h,
                    &art,
                    window,
                );
                dump_quads(
                    &h,
                    &format!("examine-{word}-{}-scrolled", scheme.word()),
                    window,
                );
            }
            // The tooltip over the inventory's first slot.
            let (mut h, art) = fresh();
            let state = GameState {
                in_world: true,
                name: "Tester".into(),
                player_id: Some(ME),
                pack: vec![item.clone()],
                appraised: vec![Appraised {
                    id: ITEM,
                    delivery: 1,
                    success: true,
                    detail: detail.clone(),
                    ..Appraised::default()
                }],
                ..GameState::default()
            };
            h.ui.windows.open(WindowId::Inventory, -1.0);
            h.frame(&state);
            let at: Rect = h
                .ui
                .drops
                .iter()
                .rev()
                .find(|(_, t)| {
                    matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. })) if *container == ME)
                })
                .map(|(r, _)| *r)
                .expect("the first slot is on screen");
            let (mx, my) = (at.x + at.w / 2.0, at.y + at.w / 2.0);
            h.move_to(mx, my);
            settle(&mut h, &state);
            assert!(!h.ui.windows.item_details().is_empty(), "the tooltip shows");
            let with = pixels(&h, &art);
            h.move_to(0.0, 0.0);
            settle(&mut h, &state);
            let without = pixels(&h, &art);
            // The tooltip's bounds: what changed, away from the slot itself.
            let (mut x0, mut y0, mut x1, mut y1) = (W, H, 0usize, 0usize);
            for y in 0..H {
                for x in 0..W {
                    #[allow(clippy::cast_precision_loss)]
                    let (fx, fy) = (x as f32, y as f32);
                    if fx >= at.x - 4.0
                        && fx <= at.x + at.w + 4.0
                        && fy >= at.y - 4.0
                        && fy <= at.y + at.h + 4.0
                    {
                        continue;
                    }
                    let (a, b) = (with[y * W + x], without[y * W + x]);
                    if (0..3).any(|i| (a[i] - b[i]).abs() > 0.5) {
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x);
                        y1 = y1.max(y);
                    }
                }
            }
            assert!(x1 > x0 && y1 > y0, "the tooltip changed the picture");
            h.move_to(mx, my);
            settle(&mut h, &state);
            #[allow(clippy::cast_precision_loss)]
            let part = Rect::new(
                x0.saturating_sub(6) as f32,
                y0.saturating_sub(6) as f32,
                (x1 - x0 + 13) as f32,
                (y1 - y0 + 13) as f32,
            );
            write_part(
                &dir.join(format!("tooltip-{word}-{}.png", scheme.word())),
                &h,
                &art,
                Some(part),
            );
            dump_quads(&h, &format!("tooltip-{word}-{}", scheme.word()), Some(part));
        }
    }
}

/// The Character window's Attributes tab with all five tabs at its default size, at interface
/// scales 1, 1.25, 1.5, 1.75 and 2 (or `PYREAL_UI_SCALE` alone), into
/// `<PYREAL_UI_SHOTS>/character-attributes-<scale>.png`. Set `PYREAL_MAP_DATS` to the retail
/// data files for the items' pictures.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_character_window_at_each_scale_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{CharacterTitles, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::{Item, Modifiers, StatRow};
    use pyreal_primitives::ObjectId;
    use pyreal_rules::slots::loc;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let item = |i: u32, name: &str, kind: u32, icon: u32, worn: u32| Item {
        id: ObjectId(0x8000_0700 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        worn,
        equip_locations: worn,
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let stat = |name: &str, wire: u32, value: i32, vital: bool, shown: String| StatRow {
        name: name.into(),
        wire,
        vital,
        shown,
        modifiers: Modifiers::of(value, value, 0),
        ..StatRow::default()
    };
    let mut stats: Vec<StatRow> = [
        ("Strength", 173),
        ("Endurance", 263),
        ("Coordination", 173),
        ("Quickness", 173),
        ("Focus", 300),
        ("Self", 300),
    ]
    .iter()
    .zip(1..)
    .map(|((n, v), w)| stat(n, w, *v, false, v.to_string()))
    .collect();
    for (w, (n, now, most)) in [
        ("Health", 254, 254),
        ("Stamina", 280, 362),
        ("Mana", 393, 398),
    ]
    .into_iter()
    .enumerate()
    {
        let w = u32::try_from(w).unwrap_or(0) * 2 + 1;
        stats.push(stat(n, w, most, true, format!("{now} / {most}")));
    }
    let state = GameState {
        in_world: true,
        connected: true,
        name: "Ethangar".into(),
        title: "Adventurer".into(),
        heritage: "Male Aluvian".into(),
        level: 90,
        unassigned_xp: 22_278_077,
        skill_credits: 6,
        player_id: Some(ObjectId(0x5000_0001)),
        stats,
        equipped: vec![
            item(
                0,
                "Long Sword",
                t::MELEE_WEAPON,
                0x0600_10DA,
                loc::MELEE_WEAPON,
            ),
            item(
                1,
                "Copper Ring",
                t::JEWELRY,
                0x0600_10B2,
                loc::FINGER_WEAR_LEFT,
            ),
        ],
        titles: CharacterTitles {
            display: 1,
            titles: vec![(1, "Adventurer".into())],
        },
        ..GameState::default()
    };
    let steps: Vec<f32> = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .map_or_else(|| vec![1.0, 1.25, 1.5, 1.75, 2.0], |s| vec![s]);
    for step in steps {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32 * step, H as f32 * step),
        };
        h.ui.options.scale = Some(step);
        h.ui.windows.open(WindowId::Character, -1.0);
        settle(&mut h, &state);
        let r =
            h.ui.windows
                .rects(step)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Character)
                .map(|(_, r)| r);
        write_part(
            &dir.join(format!("character-attributes-{step:.2}.png")),
            &h,
            &art,
            r,
        );
    }
}

/// Not a claim: the end of the Interface tab on DreamWeave with its interface shown and not, with
/// each option's tooltip, and on another server, into `<PYREAL_UI_SHOTS>/server-options-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_server_options_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::options::DREAMWEAVE_CAPTION;
    const TAB: usize = pyreal_horizon::ui::panels::options::tab::INTERFACE;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let on = |server: Option<&str>| GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        server_id: server.map(Into::into),
        ..GameState::default()
    };
    let shot = |name: &str, state: &GameState, shown: bool, tip: Option<&str>| {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        h.ui.options.server_interfaces = shown;
        h.frame(state);
        h.ui.windows.open(WindowId::Options, 0.0);
        h.ui.windows.options_page.tab = TAB;
        h.ui.windows.options_page.scroll[TAB] = f32::MAX;
        settle(&mut h, state);
        if let Some(caption) = tip {
            let page = &h.ui.windows.options_page;
            let r = page.control(caption).expect("the row");
            let list = page.control("list").expect("the list");
            h.move_to(list.x + 60.0, r.y + r.h / 2.0);
            settle(&mut h, state);
        }
        let rects = h.ui.windows.rects(1.0);
        let r = rects.iter().find(|(w, _)| *w == WindowId::Options);
        let r = r.expect("the Options window").1;
        let part = pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 40.0, r.h + 160.0);
        write_part(&dir.join(name), &h, &art, Some(part));
    };
    let dreamweave = on(Some("dreamweave"));
    shot("server-options-on.png", &dreamweave, true, None);
    shot("server-options-off.png", &dreamweave, false, None);
    shot("server-options-other.png", &on(None), true, None);
    for (name, caption) in [
        ("server-options-tip-1.png", DREAMWEAVE_CAPTION),
        ("server-options-tip-2.png", "Show Quest Markers on NPCs"),
        ("server-options-tip-3.png", "Show Debuffs on All Monsters"),
    ] {
        shot(name, &dreamweave, true, Some(caption));
    }
}

/// The Interface tab's three feature switches and each feature with its switch on and off, into
/// `<PYREAL_UI_SHOTS>`: `interface-switches.png` and `-tip.png`; `rarity-{examine,tooltip}-{on,off}`;
/// `sets-{on,off}` (the Character window and the bar); `dreamweave-{on,off}` (the whole screen).
/// Set `PYREAL_MAP_DATS` to the retail data files for the items' pictures.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_interface_feature_switches_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{DropTarget, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::draw::Rect;
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::{ExaminePane, Examined, Item, Target};
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_horizon::ui::panels::equipment_sets::EquipmentSet;
    use pyreal_horizon::ui::panels::options::EQUIPMENT_SETS_CAPTION;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::slots::loc;
    use pyreal_rules::weenie::item_type as t;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let fresh = || Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    let window = |h: &Harness, id: WindowId| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == id)
            .map(|(_, r)| r)
    };
    const ME: ObjectId = ObjectId(0x5000_0001);
    const TAB: usize = pyreal_horizon::ui::panels::options::tab::INTERFACE;
    let world = GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ME),
        ..GameState::default()
    };

    // The Interface tab, scrolled to the switches, and one switch's tooltip.
    let mut h = fresh();
    h.frame(&world);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = TAB;
    settle(&mut h, &world);
    for _ in 0..200 {
        let page = &h.ui.windows.options_page;
        let (Some(list), Some(r)) = (page.control("list"), page.control(EQUIPMENT_SETS_CAPTION))
        else {
            h.ui.windows.options_page.scroll[TAB] += 20.0;
            h.frame(&world);
            continue;
        };
        if r.bottom() <= list.bottom() - 10.0 {
            break;
        }
        h.ui.windows.options_page.scroll[TAB] += 20.0;
        h.frame(&world);
    }
    settle(&mut h, &world);
    let options = window(&h, WindowId::Options).expect("the Options window");
    write_part(&dir.join("interface-switches.png"), &h, &art, Some(options));
    let r =
        h.ui.windows
            .options_page
            .control(EQUIPMENT_SETS_CAPTION)
            .expect("the Equipment Sets row");
    let list = h.ui.windows.options_page.control("list").expect("the list");
    h.move_to(list.x + 30.0, r.y + r.h / 2.0);
    settle(&mut h, &world);
    let wide = Rect::new(options.x, options.y, options.w + 300.0, options.h + 160.0);
    write_part(
        &dir.join("interface-switches-tip.png"),
        &h,
        &art,
        Some(wide),
    );

    // Color Items by Rarity: an item graded on several lines, in the Examine window and its
    // tooltip.
    const ITEM: ObjectId = ObjectId(0x8000_0040);
    let runs: [(&str, bool, u8); 10] = [
        ("Value: 9,850", true, 0),
        ("Burden: 120", false, 0),
        ("Skill: Heavy Weapons", true, 0),
        ("Damage: 33 - 66, Fire", false, 7),
        ("Speed: Fast (31)", false, 6),
        ("Bonus to Attack Skill: +18%", false, 8),
        ("Bonus to Melee Defense: +20%", false, 9),
        ("Wield requirement: Heavy Weapons 420", true, 0),
        (
            "Spells: Blood Drinker VII, Legendary Heavy Weapon Aptitude",
            true,
            0,
        ),
        ("Workmanship: Superb (9)", true, 7),
    ];
    let detail = Examined {
        id: ITEM,
        pane: ExaminePane::Item,
        title: "Fire Tachi".into(),
        runs: runs
            .iter()
            .enumerate()
            .map(|(i, (t, new, c))| ((*t).into(), i == 0 || !new, *c))
            .collect(),
        pieces: vec![vec![
            ("Spells: ".into(), 0),
            ("Blood Drinker VII".into(), 6),
            (", ".into(), 0),
            ("Legendary Heavy Weapon Aptitude".into(), 9),
        ]],
        ..Examined::default()
    };
    for on in [true, false] {
        let word = if on { "on" } else { "off" };
        let mut h = fresh();
        h.ui.options.rarity_colours = on;
        let mut state = GameState {
            target: Some(Target {
                id: ITEM,
                name: "Fire Tachi".into(),
                ..Target::default()
            }),
            examined: Some(detail.clone()),
            examine_opened: true,
            ..world.clone()
        };
        h.frame(&state);
        state.examine_opened = false;
        settle(&mut h, &state);
        let r = window(&h, WindowId::Examine);
        write_part(&dir.join(format!("rarity-examine-{word}.png")), &h, &art, r);
        let mut h = fresh();
        h.ui.options.rarity_colours = on;
        let state = GameState {
            pack: vec![Item {
                id: ITEM,
                name: "Fire Tachi".into(),
                stack: Some(1),
                ..Item::default()
            }],
            appraised: vec![Appraised {
                id: ITEM,
                delivery: 1,
                success: true,
                detail: detail.clone(),
                ..Appraised::default()
            }],
            ..world.clone()
        };
        h.ui.windows.open(WindowId::Inventory, -1.0);
        h.frame(&state);
        let at: Rect = h
            .ui
            .drops
            .iter()
            .rev()
            .find(|(_, t)| {
                matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. })) if *container == ME)
            })
            .map(|(r, _)| *r)
            .expect("the first slot is on screen");
        h.move_to(at.x + at.w / 2.0, at.y + at.w / 2.0);
        settle(&mut h, &state);
        assert!(!h.ui.windows.item_details().is_empty(), "the tooltip shows");
        let part = Rect::new(at.x - 40.0, at.y - 20.0, 600.0, 520.0);
        write_part(
            &dir.join(format!("rarity-tooltip-{word}.png")),
            &h,
            &art,
            Some(part),
        );
    }

    // Equipment Sets: the Character window on its Sets tab and two sets on the bar.
    let item = |i: u32, name: &str, kind: u32, icon: u32, valid: u32, worn: u32| Item {
        id: ObjectId(0x8000_0600 + i),
        name: name.into(),
        ac_icon: Some(icon),
        stack: Some(1),
        worn,
        equip_locations: valid,
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let armed = GameState {
        equipped: vec![
            item(
                0,
                "Long Sword",
                t::MELEE_WEAPON,
                0x0600_10DA,
                loc::MELEE_WEAPON,
                loc::MELEE_WEAPON,
            ),
            item(
                1,
                "Kite Shield",
                t::ARMOR,
                0x0600_12F7,
                loc::SHIELD,
                loc::SHIELD,
            ),
        ],
        pack: vec![item(
            2,
            "Shortbow",
            t::MISSILE_WEAPON,
            0x0600_1599,
            loc::MISSILE_WEAPON,
            0,
        )],
        ..world.clone()
    };
    let mut h = fresh();
    h.frame(&armed);
    let sets = &mut h.ui.windows.equipment_sets;
    sets.add(EquipmentSet::from_worn(
        0x51,
        "Sword and Board",
        &armed.equipped,
    ));
    let bow = Item {
        worn: loc::MISSILE_WEAPON,
        ..armed.pack[0].clone()
    };
    sets.add(EquipmentSet::from_worn(0x52, "Archer", &[bow]));
    let ids = sets.ids();
    h.ui.windows.command_buttons.know_sets(&ids);
    h.ui.windows
        .place_command_button(&armed, 0x51, None, Some(2), &mut Vec::new());
    h.ui.windows
        .place_command_button(&armed, 0x52, None, Some(3), &mut Vec::new());
    h.ui.windows.show_sets(0.0);
    settle(&mut h, &armed);
    write(&dir.join("sets-on.png"), &h, &art);
    h.ui.options.equipment_sets = false;
    settle(&mut h, &armed);
    write(&dir.join("sets-off.png"), &h, &art);

    // Show DreamWeave Interface: the DreamWeave window open on DreamWeave.
    let dreamweave = GameState {
        host: "play.acdreamweave.com".into(),
        address: "play.acdreamweave.com:9000".into(),
        world: Some("DreamWeave".into()),
        server_id: Some("dreamweave".into()),
        ..world.clone()
    };
    let mut h = fresh();
    h.frame(&dreamweave);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    settle(&mut h, &dreamweave);
    write(&dir.join("dreamweave-on.png"), &h, &art);
    // The Character medallion's menu, which lists the window.
    let menu = |h: &mut Harness, name: &str| {
        h.move_to(1666.0, 1041.0);
        h.press();
        h.frame(&dreamweave);
        h.release();
        settle(h, &dreamweave);
        let part = Rect::new(1380.0, 760.0, 540.0, 320.0);
        write_part(&dir.join(name), h, &art, Some(part));
        // A second click shuts it.
        h.press();
        h.frame(&dreamweave);
        h.release();
        h.move_to(0.0, 0.0);
        settle(h, &dreamweave);
    };
    menu(&mut h, "dreamweave-menu-on.png");
    h.ui.options.server_interfaces = false;
    settle(&mut h, &dreamweave);
    write(&dir.join("dreamweave-off.png"), &h, &art);
    menu(&mut h, "dreamweave-menu-off.png");

    // Announce Discovered Places, under Navigation.
    let mut h = fresh();
    h.frame(&world);
    h.ui.windows.open(WindowId::Options, 0.0);
    h.ui.windows.options_page.tab = TAB;
    settle(&mut h, &world);
    let announce = pyreal_horizon::ui::panels::options::ANNOUNCE_PLACES_CAPTION;
    for _ in 0..400 {
        let page = &h.ui.windows.options_page;
        if let (Some(list), Some(r)) = (page.control("list"), page.control(announce)) {
            if r.bottom() <= list.bottom() - 120.0 {
                break;
            }
        }
        h.ui.windows.options_page.scroll[TAB] += 20.0;
        h.frame(&world);
    }
    settle(&mut h, &world);
    let options = window(&h, WindowId::Options).expect("the Options window");
    write_part(
        &dir.join("interface-navigation.png"),
        &h,
        &art,
        Some(options),
    );

    // Show Vendor Terms: the Vendor window's top.
    let shop = GameState {
        shop: Some(pyreal_client_contract::view::ShopView {
            open: true,
            sell_rate_bits: 1.4f32.to_bits(),
            buy_rate_bits: 0.9f32.to_bits(),
            buy_max_value: Some(25_000),
            buys: vec!["Weapons", "Armor"],
            ..Default::default()
        }),
        ..world.clone()
    };
    for on in [true, false] {
        let mut h = fresh();
        h.ui.options.vendor_terms = on;
        settle(&mut h, &shop);
        let r = window(&h, WindowId::Vendor).expect("the Vendor window");
        let top = Rect::new(r.x, r.y, r.w, 140.0);
        let word = if on { "on" } else { "off" };
        write_part(
            &dir.join(format!("vendor-terms-{word}.png")),
            &h,
            &art,
            Some(top),
        );
    }

    // Show Monster Weaknesses: the target bar's tooltip.
    let prowler = ObjectId(0x8000_0101);
    let facing = GameState {
        target: Some(Target {
            id: prowler,
            name: "Drudge Prowler".into(),
            relation: pyreal_horizon::ui::game::Relation::Hostile,
            health: Some(0.5),
            ..Target::default()
        }),
        ..world.clone()
    };
    for on in [true, false] {
        let mut h = fresh();
        h.ui.options.monster_weaknesses = on;
        h.ui.hud.target_weakness = Some((prowler, "Weak to fire and acid.".into()));
        h.move_to(1000.0, 70.0);
        settle(&mut h, &facing);
        let word = if on { "on" } else { "off" };
        let part = Rect::new(560.0, 0.0, 800.0, 200.0);
        write_part(
            &dir.join(format!("weakness-{word}.png")),
            &h,
            &art,
            Some(part),
        );
    }
}

/// Not a claim: a selected corpse's loot icon in each state with the pointer on it, into
/// `<PYREAL_UI_SHOTS>/corpse-loot-<state>-<scale>.png`. `PYREAL_UI_SCALE` is the interface scale
/// (default 1), on a window 1920 by 1080 times it.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_corpse_s_loot_icons_for_a_person_to_look_at() {
    use pyreal_client_contract::view::CorpseLoot;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let k: f32 = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    for (word, loot) in [
        ("unopened", CorpseLoot::Unopened),
        ("items", CorpseLoot::Items(3)),
        ("empty", CorpseLoot::Empty),
    ] {
        let mut h = Harness::with_built_in_art();
        h.screen = (W as f32 * k, H as f32 * k);
        h.ui.options.scale = Some(k);
        let state = GameState {
            in_world: true,
            connected: true,
            name: "Tester".into(),
            target: Some(pyreal_horizon::ui::game::Target {
                id: pyreal_primitives::ObjectId(0x8000_0C01),
                name: "Corpse of Drudge Prowler".into(),
                loot: Some(loot),
                ..Default::default()
            }),
            ..GameState::default()
        };
        settle(&mut h, &state);
        let icon = h.ui.art.piece(
            pyreal_horizon::ui::hud::corpse_loot::piece(loot),
            h.ui.layout_scale(h.screen),
        );
        let icon = icon.expect("the icon");
        let at = h
            .list
            .quads
            .iter()
            .find(|q| q.tex == Some(icon.tex) && q.src == icon.src)
            .map(|q| q.dst)
            .expect("drawn");
        h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
        settle(&mut h, &state);
        let part = pyreal_horizon::draw::Rect::new(660.0 * k, 30.0 * k, 760.0 * k, 110.0 * k);
        let art = Arc::clone(&h.ui.art);
        write_part(
            &dir.join(format!("corpse-loot-{word}-{k}.png")),
            &h,
            &art,
            Some(part),
        );
    }
}

/// Not a claim: the menu bar and each of its menus open, on DreamWeave with Show
/// DreamWeave Interface on and as an administrator so every entry shows, into
/// `<PYREAL_UI_SHOTS>/menu-bar-<scale>.png` and `menu-<button>-<scale>.png`. `PYREAL_UI_SCALE` is
/// the interface scale (default 1), on a window 1920 by 1080 times it.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_every_menu_of_the_menu_bar_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let k: f32 = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);
    // A window that offers the scale: 1920 by 1080 at 100%, 3840 by 2160 at 200%.
    let (sw, sh) = (W as f32 * k, H as f32 * k);
    let state = GameState {
        in_world: true,
        connected: true,
        is_admin: true,
        name: "Tester".into(),
        host: "play.acdreamweave.com".into(),
        address: "play.acdreamweave.com:9000".into(),
        world: Some("DreamWeave".into()),
        server_id: Some("dreamweave".into()),
        ..GameState::default()
    };
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                rynthsuite: true,
                server_interfaces: true,
                scale: Some(k),
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (sw, sh),
    };
    settle(&mut h, &state);
    let corner =
        pyreal_horizon::draw::Rect::new(sw - 560.0 * k, sh - 420.0 * k, 560.0 * k, 420.0 * k);
    let tag = format!("{:.0}", k * 100.0);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(
        &dir.join(format!("menu-bar-{tag}.png")),
        &h,
        &art,
        Some(corner),
    );
    // Each menu, opened from its button, found by its tooltip along the bar.
    let bar_y = sh - (14.0 + 7.0 + 17.0) * k;
    for button in ["Character", "Travel", "System"] {
        let mut x = sw - 600.0 * k;
        let mut found = false;
        while x < sw {
            h.move_to(x, bar_y);
            h.frame(&state);
            h.frame(&state);
            if h.ui
                .hud
                .shown_tip()
                .is_some_and(|(t, _)| t.starts_with(button))
            {
                found = true;
                break;
            }
            x += 4.0;
        }
        assert!(found, "the {button} button");
        h.move_to(x + 4.0 * k, bar_y);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        // The pointer off the menu, so no tooltip covers it.
        h.move_to(40.0, 40.0);
        settle(&mut h, &state);
        let file = format!("menu-{}-{tag}.png", button.to_lowercase());
        write_part(&dir.join(file), &h, &art, Some(corner));
        h.move_to(0.0, 0.0);
        h.press();
        h.frame(&state);
        h.release();
        settle(&mut h, &state);
    }
}

/// The Components tab as the game's view lists a mage's components, over the data files at
/// `PYREAL_MAP_DATS`: every scarab, a few tapers, herbs and peas, in the order the tab draws
/// them. A few have a Warn At count, so the Show All Components box starts clear: writes
/// `components-tracked.png`; then, the box ticked, `components-world.png`,
/// `components-world-herbs.png` a little down, `components-world-foot.png` with the Mana Stones,
/// `components-stones-tip.png` with the pointer on a carried count and `components-step-tip.png`
/// with it on a count's plus. An older world's data files need End of Retail's in
/// `PYREAL_UI_LATER_DATS`; `PYREAL_UI_ERA=1999` draws the Mana Stones November 1999 sold.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder and PYREAL_MAP_DATS to the data files"]
fn draw_the_components_tab_in_order_for_a_person_to_look_at() {
    use pyreal_client_contract::view::GameView as _;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_primitives::ObjectId;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let (Some(dir), Some(dats)) = (env("PYREAL_UI_SHOTS"), env("PYREAL_MAP_DATS")) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let dats = Path::new(&dats);
    let older = pyreal_dat::holds_classic_dats(dats);
    let dats = if older {
        let later =
            env("PYREAL_UI_LATER_DATS").expect("PYREAL_UI_LATER_DATS names End of Retail's");
        pyreal_dat::RetailDatStore::open_classic_with_modern(dats, Path::new(&later))
    } else {
        pyreal_dat::RetailDatStore::open_dir(dats)
    }
    .expect("the data files open");
    // A player carrying these, read back through the game's own view of them.
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    let mut world = pyreal_client_model::World::new();
    world.player = Some(PLAYER);
    let mut me = pyreal_client_model::Weenie::new(PLAYER);
    me.pwd.obj_type = pyreal_rules::weenie::item_type::CREATURE;
    world.tables.weenies.insert(PLAYER, me);
    let mut hud = pyreal_client_runtime::hud::Hud::new();
    hud.load_tables(&dats, &world);
    assert!(world.install_component_catalogue(&hud.component_catalogue));
    let carried = [
        "Platinum Scarab",
        "Lead Scarab",
        "Mana Scarab",
        "Copper Scarab",
        "Diamond Scarab",
        "Gold Scarab",
        "Iron Scarab",
        "Dark Scarab",
        "Pyreal Scarab",
        "Silver Scarab",
        "Hyssop",
        "Amaranth",
        "Yarrow",
        "Powdered Agate",
        "Brimstone",
        "Ebony Talisman",
        "Prismatic Taper",
        "Blue Taper",
        "Red Taper",
        "Grey Taper",
        "Yellow Taper",
        "Gold Scarab Pea",
        "Lead Scarab Pea",
    ];
    let mut inv = pyreal_client_model::objects::ObjectInventory::new(PLAYER);
    for (i, name) in carried.iter().enumerate() {
        let scid = (1..=0xFFFF).find(|s| {
            world
                .magic
                .catalogue
                .inq_spell_component_base(*s)
                .is_some_and(|b| b.name == *name)
        });
        let Some(scid) = scid else {
            assert!(older, "{name} is a component of the table");
            continue;
        };
        let id = ObjectId(0x6000_0000 + u32::try_from(i).unwrap());
        let mut w = pyreal_client_model::Weenie::new(id);
        w.pwd.wcid = world.magic.catalogue.scid_to_wcid(scid);
        w.pwd.name = (*name).to_owned();
        w.pwd.obj_type = pyreal_rules::weenie::item_type::SPELL_COMPONENTS;
        w.pwd.stack_size = Some(u16::try_from(10 + 7 * i).unwrap());
        w.pwd.container_id = Some(PLAYER);
        world.tables.weenies.insert(id, w);
        inv.items.push(id);
    }
    // Mana Stones, some of them filled, and the counts wanted of a few kinds.
    let mut id = 0x6000_1000;
    for (wcid, empty, filled) in [(2435, 2, 1), (2436, 1, 0), (4614, 0, 4), (4616, 0, 2)] {
        for i in 0..empty + filled {
            id += 1;
            let mut w = pyreal_client_model::Weenie::new(ObjectId(id));
            w.pwd.wcid = wcid;
            w.pwd.obj_type = pyreal_rules::weenie::item_type::MANASTONE;
            w.pwd.effects = Some(u32::from(i >= empty));
            w.pwd.container_id = Some(PLAYER);
            world.tables.weenies.insert(ObjectId(id), w);
            inv.items.push(ObjectId(id));
        }
    }
    for (wcid, n) in [(2435, 5), (4614, 10), (9060, 2)] {
        world.player_system.set_mana_stone_wanted(wcid, n);
    }
    if env("PYREAL_UI_ERA").as_deref() == Some("1999") {
        hud.era.era = pyreal_primitives::EraId::Launch;
    }
    world.tables.inventories.insert(PLAYER, inv);
    world.initialize_spell_components();
    let view = pyreal_client_runtime::hud::HudView {
        hud: &hud,
        world: &world,
    };
    let components = view.spell_components();
    let components_in_world = view.spell_components_in_world();
    let mana_stones = view.mana_stones();
    art.set_ac_store(Arc::new(dats));
    let mut state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        combat_mode: pyreal_client_contract::combat_mode::MAGIC,
        components,
        components_in_world,
        mana_stones,
        player_desc_serial: Some(1),
        ..GameState::default()
    };
    state.world_services.era_ui.void_magic = true;
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    // Warnings on two carried and one carried none of: the Lead Scarab, the Prismatic Taper and
    // the Mandrake.
    for (wcid, warn) in [(691, 10), (20631, 50), (775, 5)] {
        h.ui.windows.component_watch.set_warn(wcid, warn);
    }
    h.ui.windows
        .ask(pyreal_horizon::ui::panels::info::Ask::Components, 0.0);
    let mut s = h.ui.windows.state(WindowId::Actions);
    s.pos = Some((200.0, 120.0));
    h.ui.windows.set_state(WindowId::Actions, s);
    h.move_to(1.0, 1.0);
    settle(&mut h, &state);
    let book =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Actions)
            .map(|(_, r)| r)
            .expect("the spellbook");
    let around = Some(pyreal_horizon::draw::Rect::new(
        book.x - 20.0,
        book.y - 20.0,
        book.w + 40.0,
        book.h + 40.0,
    ));
    write_part(&dir.join("components-tracked.png"), &h, &art, around);
    let ((_, wh), _) = WindowId::Actions.geometry();
    let body = pyreal_horizon::draw::Rect::new(
        book.x + 12.0,
        book.y + pyreal_horizon::ui::kit::BODY_TOP,
        book.w - 24.0,
        wh - pyreal_horizon::ui::kit::BODY_TOP - 10.0,
    );
    // Down the list until the Mana Stone's carried count has the filled ones' tooltip.
    let list = pyreal_horizon::ui::panels::component_list_rect(body, 1.0);
    let count = pyreal_horizon::ui::panels::component_columns(body, 1.0, 10.0, 0, 0.0).carried;
    let over_it = (0..100_u16).any(|i| {
        h.move_to(count.x + count.w / 2.0, list.y + 4.0 * f32::from(i));
        h.frame(&state);
        h.frame(&state);
        h.ui.windows.tip().is_some_and(|(t, _)| t == "Mana Stone")
    });
    assert!(over_it, "the Mana Stone's tooltip");
    settle(&mut h, &state);
    write_part(&dir.join("components-stones-tip.png"), &h, &art, around);
    // The box ticked: the world's components, at 0 for none carried.
    let foot = pyreal_horizon::ui::panels::component_filter_rect(body, 1.0);
    h.move_to(foot.x + 18.0, foot.y + foot.h / 2.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    assert_eq!(
        h.ui.windows.component_watch.tracked_choice(),
        Some(false),
        "the box ticked"
    );
    h.move_to(1.0, 1.0);
    settle(&mut h, &state);
    write_part(&dir.join("components-world.png"), &h, &art, around);
    // Down among the herbs, where carried and none carried sit together.
    h.move_to(book.x + book.w / 2.0, book.y + book.h / 2.0);
    h.input.wheel = -10.0;
    h.frame(&state);
    h.move_to(1.0, 1.0);
    settle(&mut h, &state);
    write_part(&dir.join("components-world-herbs.png"), &h, &art, around);
    h.move_to(book.x + book.w / 2.0, book.y + book.h / 2.0);
    for _ in 0..40 {
        h.input.wheel = -10.0;
        h.frame(&state);
    }
    h.move_to(1.0, 1.0);
    settle(&mut h, &state);
    write_part(&dir.join("components-world-foot.png"), &h, &art, around);
    // The pointer on the plus of the third count from the foot, over the rows under it.
    let pluses: Vec<_> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - r.h).abs() < 0.5 && (r.h - 28.0).abs() < 0.5)
        .filter(|r| list.contains(r.x + r.w / 2.0, r.y + r.h / 2.0))
        .collect();
    let plus = pluses[pluses.len() - 11];
    h.move_to(plus.x + plus.w / 2.0, plus.y + plus.h / 2.0);
    settle(&mut h, &state);
    // The tooltip stands past the window's edge.
    let wider = around.map(|r| pyreal_horizon::draw::Rect::new(r.x, r.y, r.w + 80.0, r.h));
    write_part(&dir.join("components-step-tip.png"), &h, &art, wider);
}

/// Not a claim: the Spellbook's Research tab of level VIII scrolls with a spell ready to research
/// (`research-ready.png`), one short of a component (`research-needs.png`) and the Unknown filter
/// off (`research-known.png`), into `<PYREAL_UI_SHOTS>/`. With `PYREAL_TEST_DAT_DIR` the game's own
/// pictures are drawn too.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_research_tab_for_a_person_to_look_at() {
    use pyreal_assets::Decode as _;
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::panels::scribe::{ScribeSpell, ScribeView};
    use pyreal_primitives::AssetSource as _;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    // The spell table, for the spells' own names, schools and pictures.
    let mut table = None;
    if let Some(store) = pyreal_dat::testing::open_store() {
        let id = pyreal_primitives::DataId(0x0E00_000E);
        table = store
            .read(id)
            .ok()
            .and_then(|bytes| pyreal_assets::tables::SpellTable::decode_payload(id, &bytes).ok());
        art.set_ac_store(Arc::new(store));
    }
    let mut state = panes::common::in_world();
    state.world_services.features.spell_research = false;
    state.world_services.era_ui.spell_level_eight = true;
    // (name, school, known, make, scrolls carried, missing, ink, glyph, carried counts)
    let spell = |id: u32,
                 name: &str,
                 school: u32,
                 (known, make, scrolls): (bool, u32, u32),
                 missing: &[&str],
                 (ink, glyph): (&str, &str),
                 n: [u32; 7]| {
        let quill = if name.ends_with("Other") {
            "Infliction"
        } else {
            "Introspection"
        };
        let names = [
            format!("Quill of {quill}"),
            "Mana Scarab".to_owned(),
            format!("Infused Quill of {quill}"),
            ink.to_owned(),
            format!(
                "{} Quill of {}",
                if quill == "Infliction" {
                    "Inflictive"
                } else {
                    "Introspective"
                },
                ink.trim_start_matches("Ink of ")
            ),
            glyph.to_owned(),
            format!("Inscription of {name}"),
        ];
        ScribeSpell {
            name: name.to_owned(),
            spell: id,
            spell_name: format!("Incantation of {name}"),
            school,
            known,
            make,
            scrolls,
            missing: missing.iter().map(|m| (*m).to_owned()).collect(),
            parts: names.into_iter().zip(n).collect(),
            icons: Vec::new(),
            spell_icon: [0; 3],
        }
    };
    // The names and pictures of the real recipe's parts where there is one.
    let spell = |id, name: &str, school, state, missing: &[&str], inks, n: [u32; 7]| {
        use pyreal_automation::scribe as craft;
        let mut s = spell(id, name, school, state, missing, inks, n);
        if let Some(r) = craft::recipes().iter().find(|r| r.name == name) {
            let sid = r.spells.first().copied().unwrap_or(0);
            if let Some(b) = table.as_ref().and_then(|t| t.spells.get(&sid)) {
                s.spell = sid;
                s.spell_name = b.name.clone();
                s.school = b.school;
                s.spell_icon = [
                    b.icon,
                    pyreal_rules::magic::scarab_power_level(
                        pyreal_client_contract::spellbook::power_component(
                            b.raw_comps[0],
                            b.comp_key,
                        ),
                    ),
                    b.bitfield,
                ];
            }
            let classes = [
                r.base,
                craft::SCARAB,
                r.infused,
                r.ink,
                r.quill,
                r.glyph,
                r.scroll,
            ];
            s.parts = classes
                .iter()
                .zip(n)
                .map(|(c, n)| (craft::name_of(*c).to_owned(), n))
                .collect();
            s.icons = classes
                .iter()
                .map(|c| {
                    craft::icon_of(*c)
                        .map_or([0; 3], |(i, u, o)| [i, u.unwrap_or(0), o.unwrap_or(0)])
                })
                .collect();
        }
        s
    };
    let life = ("Ink of Formation", "Glyph of Health");
    let view = ScribeView {
        spells: vec![
            spell(
                4310,
                "Heal Self",
                2,
                (false, 1, 0),
                &[],
                life,
                [2, 3, 0, 2, 0, 1, 0],
            ),
            spell(
                4314,
                "Regeneration Self",
                2,
                (false, 0, 1),
                &["Glyph of Regeneration"],
                ("Ink of Formation", "Glyph of Regeneration"),
                [2, 3, 0, 2, 0, 0, 1],
            ),
            spell(
                4316,
                "Harm Other",
                2,
                (false, 0, 0),
                &["Ink of Conveyance"],
                ("Ink of Conveyance", "Glyph of Health"),
                [1, 3, 0, 0, 0, 1, 0],
            ),
            spell(
                4317,
                "Drain Health Other",
                2,
                (false, 0, 0),
                &["Ink of Conveyance", "Quill of Extraction"],
                ("Ink of Conveyance", "Glyph of Health"),
                [0, 3, 0, 0, 0, 1, 0],
            ),
            spell(
                4318,
                "Fire Protection Self",
                2,
                (false, 0, 0),
                &["Glyph of Flame"],
                ("Ink of Formation", "Glyph of Flame"),
                [2, 3, 0, 2, 0, 0, 0],
            ),
            spell(
                4319,
                "Acid Protection Self",
                2,
                (false, 0, 0),
                &["Glyph of Corrosion"],
                ("Ink of Formation", "Glyph of Corrosion"),
                [2, 3, 0, 2, 0, 0, 0],
            ),
            spell(
                4320,
                "Revitalize Self",
                2,
                (false, 0, 0),
                &["Glyph of Stamina", "Ink of Formation"],
                ("Ink of Formation", "Glyph of Stamina"),
                [2, 3, 0, 0, 0, 0, 0],
            ),
            spell(
                4321,
                "Armor Self",
                2,
                (true, 0, 0),
                &["Glyph of Armor"],
                ("Ink of Formation", "Glyph of Armor"),
                [2, 3, 0, 2, 0, 0, 0],
            ),
            spell(
                4322,
                "Focus Self",
                4,
                (false, 1, 0),
                &[],
                ("Ink of Formation", "Glyph of Focus"),
                [2, 3, 0, 2, 0, 1, 0],
            ),
            spell(
                4323,
                "Lightning Bolt",
                1,
                (false, 0, 0),
                &["Ink of Direction", "Glyph of Lightning"],
                ("Ink of Direction", "Glyph of Lightning"),
                [1, 3, 0, 0, 0, 0, 0],
            ),
            spell(
                4324,
                "Mana Renewal Self",
                2,
                (true, 0, 0),
                &["Glyph of Mana"],
                ("Ink of Formation", "Glyph of Mana"),
                [2, 3, 0, 2, 0, 0, 0],
            ),
        ],
        ..ScribeView::default()
    };
    let detail = |id: u32, name: &str, school: u32, description: &str| {
        Some((
            id,
            pyreal_client_contract::view::SpellExamineView {
                name: name.into(),
                description: description.into(),
                school,
                ..Default::default()
            },
        ))
    };
    let mut h = Harness {
        ui: HorizonUi::new(
            Arc::clone(&art),
            pyreal_horizon::options::HorizonOptions {
                rynthsuite: true,
                ..Default::default()
            },
        ),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.automation.view.scribe = Some(view);
    h.frame(&state);
    h.ui.windows.open(WindowId::Scribe, 0.0);
    let shots: [(&str, &str, u32, &str, bool); 3] = [
        (
            "research-ready.png",
            "Heal Self",
            4310,
            "Restores 90-180 points of the caster's Health.",
            true,
        ),
        (
            "research-needs.png",
            "Harm Other",
            4316,
            "Drains 48-90 points of the target's Health.",
            true,
        ),
        (
            "research-known.png",
            "Heal Self",
            4310,
            "Restores 90-180 points of the caster's Health.",
            false,
        ),
    ];
    for (file, chosen, _, description, unknown_only) in shots {
        let id =
            h.ui.windows
                .automation
                .view
                .scribe
                .as_ref()
                .and_then(|v| v.spells.iter().find(|s| s.name == chosen))
                .map_or(0, |s| s.spell);
        h.ui.windows.scribe.chosen = Some(chosen.to_owned());
        h.ui.windows.scribe.unknown_only = unknown_only;
        state.spell_detail = detail(id, &format!("Incantation of {chosen}"), 2, description);
        for _ in 0..30 {
            h.frame(&state);
        }
        h.move_to(1.0, 1.0);
        h.frame(&state);
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(id, _)| *id == WindowId::Actions)
                .map(|(_, r)| r);
        write_part(&dir.join(file), &h, &art, r);
    }
}

/// Not a claim: Find a Feature by group, with a group open, and with words typed, into
/// `<PYREAL_UI_SHOTS>/find-feature-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_find_a_feature_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        ..GameState::default()
    };
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.frame(&state);
    h.ui.windows.open(WindowId::FindFeature, 0.0);
    let settle = |h: &mut Harness| {
        for _ in 0..30 {
            h.frame(&state);
        }
    };
    settle(&mut h);
    write(&dir.join("find-feature-groups.png"), &h, &art);
    h.ui.windows.find_feature.open_groups.insert("Help".into());
    settle(&mut h);
    write(&dir.join("find-feature-help-open.png"), &h, &art);
    h.ui.windows.find_feature.set_query("loot rares");
    settle(&mut h);
    write(&dir.join("find-feature-typed.png"), &h, &art);
}

/// Not a claim: a set breastplate on the shortcut bar, the pointer resting on it, at scale 1.0 and
/// 2.0, into `<PYREAL_UI_SHOTS>/shortcut-item-tip-{1,2}x.png`. `PYREAL_MAP_DATS` names the data
/// files for the icons.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_shortcut_s_item_details_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{AppraisalSpellView, AppraisalView, MagicInfoView};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::appraisals::Appraised;
    use pyreal_horizon::ui::game::{ExaminePane, Examined, Item, Shortcut};
    use pyreal_primitives::ObjectId;
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = std::env::var_os("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let id = ObjectId(0x8000_0600);
    let plate = Item {
        id,
        name: "Soldier's Breastplate".into(),
        ac_icon: Some(0x0600_1366),
        stack: Some(1),
        equip_locations: 0x200,
        ..Item::default()
    };
    let spell = |name: &str, description: &str| AppraisalSpellView {
        resolved: true,
        name: name.into(),
        description: description.into(),
        ..AppraisalSpellView::default()
    };
    let view = AppraisalView {
        success: true,
        delivery: 1,
        value: Some(4800),
        burden: Some(900),
        valid_locations: 0x200,
        armor_level: Some(220),
        armor_mods: Some([1.0, 0.8, 1.2, 0.6, 0.4, 0.6, 0.0, 0.4]),
        workmanship: Some(8),
        equipment_set_id: Some(0x0D),
        magic: MagicInfoView {
            spells: Some(vec![
                spell(
                    "Impenetrability IV",
                    "Improves a shield or piece of armor's armor value by 150 points.",
                ),
                spell(
                    "Strength Self V",
                    "Increases the wielder's Strength by 30 points.",
                ),
            ]),
            spellcraft: Some(250),
            cur_mana: Some(900),
            max_mana: Some(1000),
            mana_rate: Some(-0.05),
            ..MagicInfoView::default()
        },
        ..AppraisalView::default()
    };
    let detail = Examined {
        id,
        pane: ExaminePane::Item,
        title: plate.name.clone(),
        runs: pyreal_presentation::appraisal::item_description_runs(&view)
            .into_iter()
            .map(|r| (r.text, r.same_line, r.color))
            .collect(),
        ..Examined::default()
    };
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        shortcuts: vec![Shortcut {
            index: 3,
            name: plate.name.clone(),
            object: Some(id),
            spell: None,
            ac_icon: plate.ac_icon,
            cooldown: None,
            look: Some(plate.clone()),
        }],
        pack: vec![plate],
        appraised: vec![Appraised::of(id, &view, detail)],
        ..GameState::default()
    };
    for (step, name) in [
        (1.0, "shortcut-item-tip-1x.png"),
        (2.0, "shortcut-item-tip-2x.png"),
    ] {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: if step > 1.0 {
                (2560.0, 1440.0)
            } else {
                (W as f32, H as f32)
            },
        };
        h.ui.options.scale = Some(step);
        settle(&mut h, &state);
        let r =
            h.ui.hud
                .drop_slots
                .iter()
                .find(|(_, s)| *s == 3)
                .map(|(r, _)| *r)
                .expect("the slot is on screen");
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        settle(&mut h, &state);
        write(&dir.join(name), &h, &art);
    }
}

/// Not a claim: the Shop's Sell tab with part of a stack to sell, as listed, with every pack
/// full, by the pad and while the sale has it split, into `<PYREAL_UI_SHOTS>/sell-part*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_part_of_a_stack_to_sell_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{ShopRow, ShopView};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let tapers = pyreal_primitives::ObjectId(0x8000_0401);
    let row = |id: u32, name: &str, plural: &str, n: i32, price: i32| ShopRow {
        item: pyreal_primitives::ObjectId(id),
        name: name.into(),
        plural_name: plural.into(),
        amount: 1,
        max_stack_size: 100,
        stack_size: n,
        price,
        ..ShopRow::default()
    };
    let shop = |full: bool, splitting: bool| GameState {
        in_world: true,
        name: "Tester".into(),
        shop: Some(ShopView {
            open: true,
            sell_mode: true,
            vendor: Some(pyreal_primitives::ObjectId(0x701F_5F97)),
            sell_list: vec![
                row(0x8000_0402, "Black Opal", "Black Opals", 4, 3_600),
                ShopRow {
                    sell_part: Some(10),
                    no_room_to_split: full,
                    ..row(tapers.0, "Prismatic Taper", "Prismatic Tapers", 100, 90)
                },
            ],
            sell_items: 14,
            sell_transaction: 3_690,
            sale_splitting: splitting,
            splitting: splitting.then_some(tapers),
            total_value: 28_380,
            sell_rate_bits: 1.4f32.to_bits(),
            buy_rate_bits: 0.9f32.to_bits(),
            buys: vec!["Gems", "Components"],
            ..ShopView::default()
        }),
        ..GameState::default()
    };
    for (name, full, pad, splitting) in [
        ("sell-part.png", false, false, false),
        ("sell-part-full.png", true, false, false),
        ("sell-part-pad.png", false, true, false),
        ("sell-part-splitting.png", false, false, true),
    ] {
        let mut h = Harness {
            ui: HorizonUi::new(Arc::clone(&art), Default::default()),
            list: DrawList::default(),
            input: InputFrame::default(),
            screen: (W as f32, H as f32),
        };
        let state = shop(full, splitting);
        settle(&mut h, &state);
        if pad {
            h.input.pad.mode = Some(pyreal_horizon::ui::input::PadHints::Cursor);
            h.input.pad.focus = h.ui.windows.sell_number;
            settle(&mut h, &state);
        }
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(w, _)| *w == WindowId::Vendor)
                .map(|(_, r)| r);
        write_part(&dir.join(name), &h, &art, r);
    }
}

/// A house's chest holding a Pack and a Sack, with the player's inventory beside it: the chest's
/// own slots, the Sack, the chest's and the Sack's menus, and a Deposit and a tidy part way.
/// Writes `house-chest*.png`. With `PYREAL_MAP_DATS` the items carry icons from the data files.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_a_house_chest_for_a_person_to_look_at() {
    use pyreal_client_contract::view::{DropTarget, ItemRunKind, ItemRunProgress, SlotDecoration};
    use pyreal_horizon::art::AcArt as _;
    use pyreal_horizon::ui::game::Item;
    use pyreal_horizon::ui::kit::Drop;
    use pyreal_primitives::ObjectId;
    use pyreal_rules::weenie::item_type as t;
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(dir) = env("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    if let Some(dats) = env("PYREAL_MAP_DATS").map(std::path::PathBuf::from) {
        let store = pyreal_dat::RetailDatStore::open_dir(&dats).expect("the data files open");
        art.set_ac_store(Arc::new(store));
    }
    let thing = |id: u32, name: &str, kind: u32, icon: u32, wcid: u32, stack: u32| Item {
        id: ObjectId(0x8000_0000 + id),
        name: name.into(),
        wcid,
        ac_icon: Some(icon),
        stack: Some(stack),
        decoration: Some(SlotDecoration {
            obj_type: kind,
            icon_id: icon,
            stack_size: stack,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    };
    let holder = |id: u32, name: &str, icon: u32, items: i32, packs: i32| {
        let mut it = thing(id, name, t::CONTAINER, icon, 0, 1);
        it.container = true;
        if let Some(d) = &mut it.decoration {
            d.is_container = true;
            d.items_capacity = items;
            d.containers_capacity = packs;
        }
        it
    };
    let taper = |id, n| {
        thing(
            id,
            "Prismatic Taper",
            t::SPELL_COMPONENTS,
            0x0600_262A,
            20631,
            n,
        )
    };
    let scarab = |id, n| thing(id, "Lead Scarab", t::SPELL_COMPONENTS, 0x0600_13E7, 691, n);
    let bread = |id, n| thing(id, "Bread", t::FOOD, 0x0600_103F, 259, n);
    let potion = |id, n| thing(id, "Mana Potion", t::MISC, 0x0600_32E2, 379, n);
    let ruby = |id, n| thing(id, "Ruby", t::GEM, 0x0600_2C9A, 2411, n);
    let me = ObjectId(0x5000_0001);
    let chest = holder(0x701, "Storage", 0x0600_1022, 120, 10);
    let sack = holder(0x720, "Sack", 0x0600_102C, 24, 0);
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(me),
        main_pack: Some(Item {
            id: me,
            name: "Tester".into(),
            container: true,
            ..Item::default()
        }),
        pack: vec![
            thing(1, "Long Sword", t::MELEE_WEAPON, 0x0600_1661, 351, 1),
            taper(2, 65),
            bread(3, 4),
            scarab(4, 12),
            thing(5, "Helmet", t::ARMOR, 0x0600_0FCF, 75, 1),
            potion(6, 3),
        ],
        pack_capacity: Some(102),
        side_packs: vec![(
            holder(0x730, "Pouch", 0x0600_1BAF, 24, 0),
            vec![taper(7, 100), ruby(8, 2)],
        )],
        loot: Some((
            chest.id,
            "Storage".into(),
            vec![
                bread(0x301, 3),
                thing(0x302, "Ring", t::JEWELRY, 0x0600_14F6, 297, 1),
                taper(0x303, 40),
                thing(0x304, "Mace", t::MELEE_WEAPON, 0x0600_1624, 331, 1),
                bread(0x305, 6),
                thing(0x306, "Leather Boots", t::ARMOR, 0x0600_0FAE, 115, 1),
                taper(0x307, 30),
                thing(0x308, "Mana Stone", t::MANASTONE, 0x0600_32D0, 2435, 1),
                thing(0x309, "Yumi", t::MISSILE_WEAPON, 0x0600_158F, 363, 1),
            ],
        )),
        loot_look: Some(chest.clone()),
        loot_capacity: Some(120),
        loot_stores: true,
        deposits: [2, 3, 4, 6, 7, 8]
            .map(|i| ObjectId(0x8000_0000 + i))
            .to_vec(),
        loot_packs: vec![
            (
                holder(0x710, "Pack", 0x0600_1BAF, 24, 0),
                vec![ruby(0x311, 5), potion(0x312, 8)],
            ),
            (
                sack.clone(),
                vec![
                    scarab(0x321, 9),
                    thing(0x322, "Black Opal", t::GEM, 0x0600_2CB3, 2402, 1),
                    scarab(0x323, 21),
                    ruby(0x324, 1),
                    thing(0x325, "Necklace", t::JEWELRY, 0x0600_1550, 622, 1),
                ],
            ),
        ],
        ..GameState::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (W as f32, H as f32),
    };
    h.ui.windows.open(WindowId::Inventory, 0.0);
    settle(&mut h, &state);
    let window = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Loot)
            .map(|(_, r)| r)
    };
    let tile = |h: &Harness, id: ObjectId| {
        h.ui.drops
            .iter()
            .find(|(r, d)| {
                r.w < 60.0 && matches!(d, Some(Drop::Target(DropTarget::Container(c))) if *c == id)
            })
            .map(|(r, _)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
            .expect("the pack column's tile")
    };
    let click = |h: &mut Harness, at: (f32, f32), button: usize| {
        h.move_to(at.0, at.1);
        h.input.down[button] = true;
        h.input.pressed[button] = true;
        h.frame(&state);
        h.input.down[button] = false;
        h.input.released[button] = true;
        h.frame(&state);
    };
    write_part(&dir.join("house-chest-screen.png"), &h, &art, None);
    write_part(&dir.join("house-chest.png"), &h, &art, window(&h));
    // The pointer on Deposit, the leftmost of the foot's buttons, and on the broom.
    let r = window(&h).expect("the loot window is open");
    let targets = h.input.nav.last.targets.iter().map(|t| t.rect);
    let inside: Vec<_> = targets.filter(|t| r.contains(t.x, t.y)).collect();
    for (name, w, tall) in [("deposit", 88.0, 22.0), ("broom", 34.0, 26.0)] {
        let b = inside
            .iter()
            .filter(|t| (t.w - w).abs() < 0.5 && (t.h - tall).abs() < 0.5)
            .min_by(|a, b| a.x.total_cmp(&b.x))
            .expect("the button");
        h.move_to(b.x + b.w / 2.0, b.y + b.h / 2.0);
        settle(&mut h, &state);
        write_part(
            &dir.join(format!("house-chest-tip-{name}.png")),
            &h,
            &art,
            None,
        );
    }
    let at = tile(&h, sack.id);
    click(&mut h, at, 0);
    h.move_to(0.0, 0.0);
    settle(&mut h, &state);
    write_part(&dir.join("house-chest-sack.png"), &h, &art, window(&h));
    for (id, name) in [(chest.id, "chest"), (sack.id, "sack")] {
        let at = tile(&h, id);
        click(&mut h, at, 1);
        settle(&mut h, &state);
        write_part(
            &dir.join(format!("house-chest-menu-{name}.png")),
            &h,
            &art,
            window(&h),
        );
        h.ui.windows.close_menus();
        h.move_to(0.0, 0.0);
        settle(&mut h, &state);
    }
    h.move_to(0.0, 0.0);
    for (kind, done, total, name) in [
        (ItemRunKind::Deposit, 2, 4, "depositing"),
        (ItemRunKind::TidyChest, 7, 18, "tidying"),
    ] {
        let going = GameState {
            item_run: Some(ItemRunProgress { kind, done, total }),
            ..state.clone()
        };
        settle(&mut h, &going);
        write_part(
            &dir.join(format!("house-chest-{name}.png")),
            &h,
            &art,
            window(&h),
        );
    }
}

/// Not a claim: a vendor's Shop window with the Inventory window opened for it at three screen
/// sizes, the question of an unfinished shop over them, and that question on the Shop window
/// popped out over it, into `<PYREAL_UI_SHOTS>/shop-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_shop_its_inventory_and_its_question_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    store::init();
    let (open, asked) = crate::hud::questions_on_top::shop_and_question();
    for screen in [(1920.0f32, 1080.0f32), (1440.0, 900.0), (1024.0, 768.0)] {
        let mut h = Harness::with_built_in_art();
        h.screen = screen;
        h.move_to(1.0, 1.0);
        let art = Arc::clone(&h.ui.art);
        settle(&mut h, &open);
        write(&dir.join(format!("shop-{}.png", screen.0)), &h, &art);
        settle(&mut h, &asked);
        write(
            &dir.join(format!("shop-question-{}.png", screen.0)),
            &h,
            &art,
        );
    }
    let mut h = crate::hud::questions_on_top::popped_shop(&asked);
    let art = Arc::clone(&h.ui.art);
    for _ in 0..30 {
        crate::hud::questions_on_top::frame_at(&mut h, &asked, 1.0);
    }
    write(&dir.join("shop-question-popped-game.png"), &h, &art);
    let pane = panes::popout::pane(&mut h, WindowId::Vendor);
    let (w, ht) = pane.size;
    let list = std::mem::take(&mut pane.list);
    #[allow(clippy::cast_precision_loss)]
    let size = (w as f32, ht as f32);
    (h.screen, h.list) = (size, list);
    write(&dir.join("shop-question-popped.png"), &h, &art);
}
