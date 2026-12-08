//! The bars centred across the screen (the parameter bar, the selection's bar, the stance, the
//! hotbars and the EXP bar): on the screen's middle at the common sizes in play and in HUD Layout,
//! kept there when resized, and a layout saved before they were centred loaded where it was.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Relation, Target};
use pyreal_horizon::ui::layout::{parse, render, HudLayout, Placement};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use crate::Harness;

/// The screens players use most, each at the largest interface scale it offers.
const SIZES: [((f32, f32), f32); 4] = [
    ((1280.0, 720.0), 1.0),
    ((1920.0, 1080.0), 1.0),
    ((2560.0, 1440.0), 1.5),
    ((3840.0, 2160.0), 2.0),
];

const BARS: [&str; 5] = ["parameter", "target", "stance", "hotbars", "exp"];

/// How far, in screen pixels, a bar's box may stand off the middle: the overhang of its text's
/// glyph boxes past the bar.
const GLYPHS: f32 = 2.0;

/// How far off the middle `name`'s box `r` stands, at layout scale `k`: the hotbars' box less the
/// bar's number before the slots.
fn box_off(name: &str, r: Rect, sw: f32, k: f32) -> f32 {
    if name == "hotbars" {
        let tag = r.w - SLOTS * k;
        off(Rect::new(r.x + tag, r.y, r.w - tag, r.h), sw)
    } else {
        off(r, sw)
    }
}

/// The hotbars' slots' width with their frames, in layout units.
const SLOTS: f32 = 552.0;

/// The sample player in `combat_mode`, a creature selected.
fn player(combat_mode: u32) -> GameState {
    let mut state = GameState::preview();
    state.in_world = true;
    state.combat_mode = combat_mode;
    state.target = Some(Target {
        id: ObjectId(2),
        name: "Drudge Skulker".into(),
        relation: Relation::Hostile,
        health: Some(0.6),
        level: Some(12),
        ..Default::default()
    });
    state
}

fn on(screen: (f32, f32), step: f32, state: &GameState) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.options.scale = Some(step);
    h.screen = screen;
    h.frame(state);
    h.frame(state);
    h
}

fn outline(h: &Harness, name: &str) -> Rect {
    h.ui.hud
        .layout
        .outlines
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
        .unwrap_or_else(|| panic!("{name}'s box"))
}

/// The shortcut bar's twelve slots as shown.
fn slots(h: &Harness) -> Rect {
    let s = &h.ui.hud.drop_slots;
    assert_eq!(s.len(), 12);
    let (x0, y0) = (s[0].0.x, s[0].0.y);
    let x1 = s.iter().map(|(r, _)| r.right()).fold(x0, f32::max);
    Rect::new(x0, y0, x1 - x0, s[0].0.h)
}

/// How far right of the middle of a screen `sw` wide `r` stands.
fn off(r: Rect, sw: f32) -> f32 {
    r.x + r.w / 2.0 - sw / 2.0
}

fn close(a: Rect, b: Rect, by: f32) -> bool {
    (a.x - b.x).abs() <= by
        && (a.y - b.y).abs() <= by
        && (a.w - b.w).abs() <= by
        && (a.h - b.h).abs() <= by
}

/// At each common size, in peace and in a melee stance, in play and in HUD Layout: every bar's box
/// stands on the screen's middle and is the same in both, and the hotbars' slots are on it to the
/// pixel, their number before them.
#[test]
fn the_centred_bars_stand_on_the_screen_s_middle_in_play_and_in_hud_layout() {
    for (screen, step) in SIZES {
        for mode in [1, 2] {
            let state = player(mode);
            let mut h = on(screen, step, &state);
            let k = h.ui.layout_scale(screen);
            let at = |n: &str| format!("{n} at {screen:?} {k} in mode {mode}");
            let played: Vec<Rect> = BARS.iter().map(|n| outline(&h, n)).collect();
            let slots = slots(&h);
            assert!(off(slots, screen.0).abs() <= 0.5, "{}", at("slots"));
            h.ui.windows.open(WindowId::Layout, h.ui.time);
            h.frame(&state);
            h.frame(&state);
            for (name, play) in BARS.iter().zip(played) {
                let laid = outline(&h, name);
                let o = box_off(name, laid, screen.0, k);
                assert!(o.abs() <= GLYPHS, "{}: {laid:?}", at(name));
                assert!(close(laid, play, 0.01), "{}: {laid:?} {play:?}", at(name));
            }
            // The hotbars' box: the slots' frames and the bar's number before them.
            let bars = outline(&h, "hotbars");
            assert!(bars.right() - slots.right() <= 2.0 * k + 0.01, "{bars:?}");
            let tag = slots.x - bars.x;
            assert!(tag > 0.0 && tag <= 24.0 * k, "{bars:?} {slots:?}");
            // In a melee stance the power bar spans the slots, the attack heights over its right
            // end, the chosen height's arrow there within its glyph's overhang.
            if mode == 2 {
                let stance = outline(&h, "stance");
                assert!((stance.x - slots.x).abs() <= 0.5, "{}", at("stance"));
                assert!((stance.w - slots.w).abs() <= GLYPHS, "{}", at("stance"));
            }
        }
    }
}

/// Resized in HUD Layout, each bar stays on the screen's middle, and the pointer finds the stance's
/// button where it shows.
#[test]
fn a_centred_bar_resized_in_hud_layout_stays_on_the_screen_s_middle() {
    for (screen, step) in [SIZES[0], SIZES[2]] {
        let state = player(1);
        let mut h = on(screen, step, &state);
        let k = h.ui.layout_scale(screen);
        let home: Vec<Rect> = BARS.iter().map(|n| outline(&h, n)).collect();
        for scale in [0.6, 1.4, 2.0] {
            for name in BARS {
                h.ui.hud.layout.placements.insert(
                    name.into(),
                    Placement {
                        scale,
                        ..Placement::default()
                    },
                );
            }
            h.frame(&state);
            h.frame(&state);
            for (name, was) in BARS.iter().zip(&home) {
                let r = outline(&h, name);
                let at = format!("{name} at {screen:?} {k} made {scale}: {r:?}");
                let o = box_off(name, r, screen.0, k * scale);
                assert!(o.abs() <= GLYPHS * scale, "{at}");
                assert!((r.w - was.w * scale).abs() <= 0.5 * scale, "{at}");
            }
            let slots = slots(&h);
            assert!(
                off(slots, screen.0).abs() <= 0.5,
                "slots made {scale}: {slots:?}"
            );
        }
        // The stance's button, at twice its size, answers where it shows.
        let toggle = outline(&h, "stance");
        h.move_to(toggle.x + toggle.w / 2.0, toggle.y + toggle.h / 2.0);
        h.press();
        let mut out = h.frame(&state).actions;
        h.release();
        out.extend(h.frame(&state).actions);
        assert!(
            out.contains(&pyreal_horizon::ui::ACTION_TOGGLE_COMBAT),
            "{toggle:?} at {screen:?}"
        );
    }
}

/// Resized in HUD Layout, the power bar in a melee stance stays on the screen's middle, the attack
/// heights over its end growing with it.
#[test]
fn a_resized_power_bar_stays_on_the_screen_s_middle() {
    for (screen, step) in [SIZES[0], SIZES[2]] {
        let state = player(2);
        let mut h = on(screen, step, &state);
        for scale in [0.6, 1.4] {
            h.ui.hud.layout.placements.insert(
                "stance".into(),
                Placement {
                    scale,
                    ..Placement::default()
                },
            );
            h.frame(&state);
            h.frame(&state);
            let r = outline(&h, "stance");
            let o = off(r, screen.0);
            assert!(o.abs() <= GLYPHS * scale, "{screen:?} made {scale}: {r:?}");
        }
    }
}

/// A layout saved before the bars were centred, moved and resized, in the file as it was kept.
const SAVED_BEFORE: &str = "exp 30.0 -20.0 1.30\n\
    hotbars -40.0 10.0 0.80\n\
    minimap -12.0 6.0 1.10\n\
    parameter 25.0 15.0 1.20\n\
    stance 50.0 0.0 1.50\n\
    target -15.0 40.0 0.70\n";

/// Each bar's box at one screen size.
type Boxes = ((f32, f32), [(&'static str, [f32; 4]); 5]);

/// Where that layout put each bar, at each common size, in peace with a creature selected, as the
/// client drew it at a9741d70 (x, y, w, h).
const WHERE_IT_WAS: [Boxes; 4] = [
    (
        (1280.0, 720.0),
        [
            ("target", [522.0, 63.67, 207.9, 17.03]),
            ("parameter", [389.0, 18.0, 660.0, 19.2]),
            ("stance", [631.33, 638.67, 150.0, 30.0]),
            ("hotbars", [424.33, 668.0, 304.8, 25.6]),
            ("exp", [483.0, 684.67, 482.3, 21.67]),
        ],
    ),
    (
        (1920.0, 1080.0),
        [
            ("target", [784.0, 97.0, 309.4, 24.5]),
            ("parameter", [583.5, 27.0, 990.0, 28.8]),
            ("stance", [947.0, 958.0, 225.0, 45.0]),
            ("hotbars", [637.0, 1002.0, 456.8, 38.4]),
            ("exp", [725.0, 1028.0, 720.2, 31.2]),
        ],
    ),
    (
        (2560.0, 1440.0),
        [
            ("target", [1016.5, 146.0, 463.4, 36.4]),
            ("parameter", [715.25, 40.5, 1485.0, 43.2]),
            ("stance", [1260.5, 1257.0, 337.5, 67.5]),
            ("hotbars", [795.0, 1323.0, 685.6, 57.6]),
            ("exp", [928.0, 1364.0, 1077.7, 44.2]),
        ],
    ),
    (
        (3840.0, 2160.0),
        [
            ("target", [1569.0, 196.4, 616.7, 47.32]),
            ("parameter", [1167.0, 54.0, 1980.0, 57.6]),
            ("stance", [1894.0, 1916.0, 450.0, 90.0]),
            ("hotbars", [1274.0, 2004.0, 913.6, 76.8]),
            ("exp", [1451.0, 2058.0, 1435.2, 59.8]),
        ],
    ),
];

/// A layout file kept before the bars were centred loads with each bar where it was, to the
/// pixel and a half its letters may round to, at every common size; kept again, it reads back the same and is not moved twice.
#[test]
fn a_layout_saved_before_the_bars_were_centred_loads_where_it_was() {
    let dir = std::env::temp_dir().join(format!("pyreal-hud-centred-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("horizon-hud-before.txt");
    std::fs::write(&file, SAVED_BEFORE).expect("the old file");
    let mut loaded = HudLayout::load(file.clone());
    assert!(!loaded.unsaved());
    assert_eq!(
        loaded.placements["minimap"],
        Placement {
            dx: -12.0,
            dy: 6.0,
            scale: 1.1
        },
        "an element that did not move is left as it was"
    );
    for (screen, was) in WHERE_IT_WAS {
        let state = player(1);
        let step = SIZES.iter().find(|(s, _)| *s == screen).map(|(_, k)| *k);
        let mut h = on(screen, step.expect("a size"), &state);
        h.ui.hud.layout.placements = loaded.placements.clone();
        h.frame(&state);
        h.frame(&state);
        for (name, [x, y, w, hh]) in was {
            let r = outline(&h, name);
            assert!(
                close(r, Rect::new(x, y, w, hh), 1.5),
                "{name} at {screen:?}: {r:?}, was at {x} {y} {w} {hh}"
            );
        }
    }
    loaded.save().expect("kept");
    let kept = std::fs::read_to_string(&file).expect("the file");
    assert!(kept.starts_with("version 2\n"), "{kept}");
    let again = HudLayout::load(file);
    for (name, p) in &loaded.placements {
        let q = again.placements[name];
        assert!(
            (p.dx - q.dx).abs() <= 0.05 && (p.dy - q.dy).abs() <= 0.05 && p.scale == q.scale,
            "{name}: {p:?} read back as {q:?}"
        );
    }
    assert_eq!(parse(&render(&again.placements)), again.placements);
    let _ = std::fs::remove_dir_all(dir);
}
