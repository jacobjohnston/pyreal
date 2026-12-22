//! RynthSuite's flat look (`pyreal_rynthai_panel::flat`): every control on one sheet, for a person
//! to look at.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::scheme::ColourScheme;
use pyreal_horizon::ui::HorizonUi;
use pyreal_rynthai_panel::flat::{self, Frame, Look, RowMark};
use pyreal_rynthai_panel::glyphs::Glyph;
use pyreal_rynthai_panel::theme::{Custom, Theme};
use pyreal_rynthai_panel::ui::Ui;
use pyreal_ui_kit::colours::Colours;
use pyreal_ui_kit::paint::Painter;
use pyreal_ui_kit::widgets::{Ctx, WindowState};

use crate::Harness;

/// Every control in a frame, in `t`, at 150% of the interface's size.
fn sheet(art: &Arc<Art>, t: Theme) -> Harness {
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(art), HorizonOptions::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1100.0, 700.0),
    };
    let colours = Colours::default();
    let mut input = InputFrame {
        mouse: (-10.0, -10.0),
        ..InputFrame::default()
    };
    let mut p = Painter {
        list: &mut h.list,
        art,
        scale: 1.5,
        screen: h.screen,
        fade: 1.0,
    };
    let mut ctx = Ctx {
        time: 5.0,
        dt: 1.0 / 60.0,
        input: &mut input,
        colours: &colours,
        hot: false,
    };
    let mut s = WindowState {
        open: true,
        pop_out: true,
        ..WindowState::default()
    };
    let frame = Frame {
        title: "RynthSuite look",
        glyph: Glyph::Sliders,
        opacity: 1.0,
        size: 100,
    };
    let win = flat::window(
        &mut p,
        &mut ctx,
        &mut s,
        t,
        frame,
        (700.0, 470.0),
        (20.0, 20.0),
    );
    let b = win.body;
    let mut ui = Ui::with_theme(&mut p, &mut ctx, 100, t);
    let k = ui.k;
    let row = 22.0 * k;
    let gap = 6.0 * k;
    let half = (b.w - gap) / 2.0;
    let mut y = flat::section(&mut ui, b.x, b.y, half, "Keys");
    let mut x = b.x;
    for (label, look, w) in [
        ("Save", Look::Plain, 52.0),
        ("Stop", Look::Lit, 52.0),
        ("Delete", Look::Danger, 60.0),
        (
            "Rename",
            Look::Off("Use Save As to save the new route."),
            64.0,
        ),
    ] {
        flat::key(&mut ui, label, Rect::new(x, y, w * k, row), label, look);
        x += w * k + gap;
    }
    y += row + gap;
    let mut x = b.x;
    for (g, look, light) in [
        (Glyph::Skull, Look::Plain, Some(true)),
        (Glyph::Footprints, Look::Lit, Some(true)),
        (Glyph::TreasureChest, Look::Plain, Some(false)),
        (Glyph::Gear, Look::Off("Not yet."), None),
    ] {
        flat::icon_key(
            &mut ui,
            "icon",
            Rect::new(x, y, 27.0 * k, 27.0 * k),
            g,
            look,
            light,
            "A key",
        );
        x += 27.0 * k + 2.0 * k;
    }
    let chip = 18.0 * k;
    let cx = b.x + half - 3.0 * chip;
    flat::chip(
        &mut ui,
        "lock",
        Rect::new(cx, y + 4.0 * k, chip, chip),
        Glyph::LockOpen,
        "",
        false,
    );
    flat::chip(
        &mut ui,
        "menu",
        Rect::new(cx + chip, y + 4.0 * k, chip, chip),
        Glyph::DotsThree,
        "",
        true,
    );
    flat::chip(
        &mut ui,
        "close",
        Rect::new(cx + 2.0 * chip, y + 4.0 * k, chip, chip),
        Glyph::X,
        "",
        false,
    );
    y += 27.0 * k + gap;
    y = flat::section(&mut ui, b.x, y, half, "Choices");
    flat::segments(
        &mut ui,
        "end",
        Rect::new(b.x, y, half, row),
        &["Once", "Loop", "There and back"],
        Some(1),
        None,
    );
    y += row + gap;
    flat::segments(
        &mut ui,
        "go for",
        Rect::new(b.x, y, half, row),
        &["Nearest", "Biggest pack", "Most XP"],
        Some(0),
        Some("Not yet."),
    );
    y += row + gap;
    y = flat::section(&mut ui, b.x, y, half, "Fields");
    flat::field_unit(
        &mut ui,
        Rect::new(b.x, y, 70.0 * k, row),
        "175",
        "yd",
        true,
        true,
        true,
        false,
    );
    flat::field_unit(
        &mut ui,
        Rect::new(b.x + 76.0 * k, y, 70.0 * k, row),
        "30",
        "%",
        true,
        true,
        true,
        true,
    );
    // Lit: its list is open.
    flat::dropdown(
        &mut ui,
        "route",
        Rect::new(b.x + 152.0 * k, y, half - 152.0 * k, row),
        "Mayoi loop",
        Look::Lit,
    );
    y += row + gap;
    flat::field(
        &mut ui,
        Rect::new(b.x, y, 146.0 * k, row),
        "Iron salvage",
        false,
        false,
        false,
        false,
    );
    flat::dropdown(
        &mut ui,
        "off",
        Rect::new(b.x + 152.0 * k, y, half - 152.0 * k, row),
        "Lowest health",
        Look::Off("Not yet."),
    );
    y += row + gap;
    flat::dropdown_hint(
        &mut ui,
        "profile",
        Rect::new(b.x, y, 146.0 * k, row),
        None,
        "Choose a profile",
        Look::Plain,
    );
    // A table's quiet list, set here and following the default.
    flat::cell_dropdown(
        &mut ui,
        "pet",
        Rect::new(b.x + 152.0 * k, y, 80.0 * k, row),
        "Fire",
        true,
        Look::Plain,
    );
    flat::cell_dropdown(
        &mut ui,
        "prefer",
        Rect::new(b.x + 238.0 * k, y, half - 238.0 * k, row),
        "Auto",
        false,
        Look::Plain,
    );
    y += row + gap;
    y = flat::section(&mut ui, b.x, y, half, "Switches");
    flat::check(
        &mut ui,
        "a",
        Rect::new(b.x, y, half / 2.0, row),
        "Hunt On Login",
        true,
        Look::Plain,
    );
    flat::check(
        &mut ui,
        "b",
        Rect::new(b.x + half / 2.0, y, half / 2.0, row),
        "Roam",
        false,
        Look::Plain,
    );
    y += row;
    flat::check(
        &mut ui,
        "c",
        Rect::new(b.x, y, half, row),
        "Keep Hunting After Death",
        false,
        Look::Off("Not yet."),
    );
    y += row + gap;
    flat::slider(
        &mut ui,
        "range",
        Rect::new(b.x, y, half, row),
        0.55,
        Look::Plain,
    );
    y += row;
    flat::slider(
        &mut ui,
        "radius",
        Rect::new(b.x, y, half, row),
        0.3,
        Look::Off("Not yet."),
    );

    // The right half: a readout band and a table.
    let rx = b.x + half + gap;
    let mut y = flat::section(&mut ui, rx, b.y, half, "Readout");
    let band = Rect::new(rx, y, half, 26.0 * k);
    flat::readout(&mut ui, band);
    let tt = ui.t;
    flat::label(
        &mut ui,
        band.x + 10.0 * k,
        band.y,
        band.h,
        "Running",
        tt.accent,
    );
    let mono = ui.style(pyreal_rynthai_panel::ui::Face::Dash10, tt.text, 0.0);
    ui.text(mono, band.x + 90.0 * k, band.y, band.h, "STEP 6 / 12");
    y += band.h + gap;
    y = flat::section(&mut ui, rx, y, half, "Table");
    let head = Rect::new(rx, y, half, 20.0 * k);
    flat::table_head(
        &mut ui,
        head,
        &[
            ("#", rx + 8.0 * k),
            ("Step", rx + 40.0 * k),
            ("Where", rx + 120.0 * k),
        ],
    );
    y += head.h;
    let body = ui.style(pyreal_rynthai_panel::ui::Face::Narrow11, tt.text, 0.0);
    let figures = ui.style(pyreal_rynthai_panel::ui::Face::Dash10, tt.dim, 0.0);
    for (i, (step, at)) in [
        ("Waypoint", "42.10N 33.60E"),
        ("Wait", "3 seconds"),
        ("Jump", "facing 90, 30 percent"),
        ("Waypoint", "42.18N 33.55E"),
        ("Portal", "Portal to Yaraq"),
        ("Recall", "Lifestone Recall"),
    ]
    .iter()
    .enumerate()
    {
        let r = Rect::new(rx, y, half, 20.0 * k);
        // The pointer rests on the second row.
        ui.ctx.input.mouse = if i == 1 {
            (r.x + r.w / 2.0, r.y + r.h / 2.0)
        } else {
            ui.ctx.input.mouse
        };
        flat::table_row(
            &mut ui,
            r,
            i,
            RowMark {
                selected: i == 2,
                active: i == 3,
            },
        );
        ui.text(figures, rx + 8.0 * k, y, r.h, &format!("{}", i + 1));
        ui.text(body, rx + 40.0 * k, y, r.h, step);
        ui.text(body, rx + 120.0 * k, y, r.h, at);
        y += r.h;
    }
    ui.flush_text();
    drop(ui);
    h
}

/// A typed box's selection is drawn in the theme's accent, not the kit's fixed gold.
#[test]
fn a_typed_boxs_selection_takes_the_themes_accent() {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)));
    let t = Theme::custom(&Custom::from_all([
        0xFF5B_D6C8,
        0xFFF0_E070,
        0xFF14_1C24,
        0xFF0E_141A,
        0xFF22_2E3A,
        0xFF3A_4A5A,
        0xFFE6_EEF4,
        0xFF8A_9AA8,
    ]));
    let colours = Colours::default();
    let mut list = DrawList::default();
    let mut input = InputFrame::default();
    let r = Rect::new(10.0, 10.0, 160.0, 22.0);
    let mut text = "175".to_owned();
    let mut focus = 7;
    for frame in 0..2 {
        {
            let mut p = Painter {
                list: &mut list,
                art: &art,
                scale: 1.0,
                screen: (400.0, 200.0),
                fade: 1.0,
            };
            let mut ctx = Ctx {
                time: 5.0,
                dt: 1.0 / 60.0,
                input: &mut input,
                colours: &colours,
                hot: false,
            };
            let mut ui = Ui::with_theme(&mut p, &mut ctx, 100, t);
            flat::entry(
                &mut ui,
                "range",
                r,
                &mut text,
                &mut focus,
                7,
                flat::Entry::words(),
            );
        }
        if frame == 0 {
            list.quads.clear();
            input.edit.anchor = 0;
            input.edit.caret = 3;
        }
    }
    let want = Theme::a(t.accent, 0.4);
    let drawn: Vec<u32> = list.quads.iter().map(|q| q.colour).collect();
    assert!(drawn.contains(&want), "{want:08X} in {drawn:08X?}");
    assert!(!drawn.contains(&pyreal_ui_kit::edit::SELECTION));
}

/// An instrument: every control of the flat look in Pyreal's two schemes and in Custom colours,
/// into `<PYREAL_UI_SHOTS>/rynth-kit-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_rynthsuite_look_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let colours = Colours::default();
    for (scheme, name) in [
        (ColourScheme::Horizon, "horizon"),
        (ColourScheme::ThroneOfDestiny, "throne"),
    ] {
        let pieces = pyreal_horizon::pieces::Pieces::built_in();
        let art = Arc::new(Art::new(Arc::new(pieces)).with_scheme(scheme.scheme()));
        let h = sheet(&art, Theme::pyreal(colours.text(), colours.dim()));
        crate::ui_shots::write(&dir.join(format!("rynth-kit-{name}.png")), &h, &art);
    }
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)));
    let custom = Custom::from_all([
        0xFF5B_D6C8,
        0xFFF0_E070,
        0xFF14_1C24,
        0xFF0E_141A,
        0xFF22_2E3A,
        0xFF3A_4A5A,
        0xFFE6_EEF4,
        0xFF8A_9AA8,
    ]);
    let h = sheet(&art, Theme::custom(&custom));
    crate::ui_shots::write(&dir.join("rynth-kit-custom.png"), &h, &art);
}
