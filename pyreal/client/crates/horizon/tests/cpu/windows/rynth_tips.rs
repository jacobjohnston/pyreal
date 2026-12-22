//! RynthSuite's tooltips flow as paragraphs: every tooltip the pointer finds in its windows (each
//! Settings tab scrolled through, the dashboard, Navigation, Monsters, Items and the Loot Editor)
//! has no line break inside a sentence, its paragraphs stand a gap apart where one runs over a
//! line, and laid out at interface scale 1 and 2 it breaks no line where the next word would
//! still fit.

use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::options::HorizonOptions;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::rynth_settings;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::HorizonUi;
use pyreal_rynthai_panel::Unported;
use pyreal_ui_kit::paint::Painter;
use pyreal_ui_kit::widgets::{paragraphs, tooltip_early_break, tooltip_spaced, TOOLTIP_GAP};

use super::common::{click_rect, in_world};
use crate::Harness;

type Tip = (String, Vec<String>);

fn harness() -> (Harness, Arc<Art>) {
    let pieces = pyreal_horizon::pieces::Pieces::built_in();
    let art = Arc::new(Art::new(Arc::new(pieces)));
    let options = HorizonOptions {
        rynthsuite: true,
        ..HorizonOptions::default()
    };
    let mut h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), options),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    // What isn't ported is drawn too, with its own tooltips.
    h.ui.windows.rynth_unported = Unported(true);
    (h, art)
}

fn note(seen: &mut Vec<Tip>, h: &Harness) {
    if let Some(tip) = h.ui.windows.tip() {
        if !seen.contains(tip) {
            seen.push(tip.clone());
        }
    }
}

/// The window `id`'s place on the screen.
fn rect_of(h: &Harness, id: WindowId) -> Rect {
    h.ui.windows
        .rects(h.ui.layout_scale(h.screen))
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
        .expect("open")
}

/// Every tooltip in `r`, the pointer resting on each point of a grid `step` apart.
fn sweep(h: &mut Harness, state: &GameState, r: Rect, step: f32, seen: &mut Vec<Tip>) {
    let mut y = r.y + step / 2.0;
    while y < r.bottom() {
        let mut x = r.x + step / 2.0;
        while x < r.right() {
            h.move_to(x, y);
            h.frame(state);
            note(seen, h);
            x += step;
        }
        y += step;
    }
}

/// Opens the window `name` and gives it a few frames to settle.
fn open(h: &mut Harness, state: &GameState, name: &str) {
    h.ui.windows.open_by_name(name);
    for _ in 0..6 {
        h.frame(state);
    }
}

/// The Settings window's control `name`, where it is drawn.
fn control(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.windows
        .rynth_settings
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

/// Every tooltip of the Settings window: each tab, its rows a page at a time.
fn settings_tips(h: &mut Harness, state: &GameState, seen: &mut Vec<Tip>) {
    open(h, state, "rynth-settings");
    let controls = control;
    for t in rynth_settings::tabs() {
        let Some(at) = controls(h, &format!("tab {}", t.name)) else {
            continue;
        };
        click_rect(h, state, at);
        h.ui.windows.rynth_settings.scroll = 0.0;
        h.frame(state);
        let win = rect_of(h, WindowId::RynthSettings);
        let top = controls(h, "summary")
            .or_else(|| controls(h, "pyreal options"))
            .map_or(win.y + 80.0, |r| r.bottom() + 4.0);
        let left = at.right() + 24.0;
        let bottom = win.bottom() - 30.0;
        for _ in 0..60 {
            // Each row once, at the middle of a control on it.
            let mut ys: Vec<f32> =
                h.ui.windows
                    .rynth_settings
                    .controls
                    .iter()
                    .filter(|(n, _)| !n.starts_with("tab "))
                    .map(|(_, r)| (r.y + r.h.min(24.0) / 2.0).round())
                    .filter(|y| (top..bottom).contains(y))
                    .collect();
            ys.sort_by(f32::total_cmp);
            ys.dedup_by(|a, b| (*a - *b).abs() < 6.0);
            for y in ys {
                h.move_to(left, y);
                h.frame(state);
                note(seen, h);
            }
            let before = h.ui.windows.rynth_settings.scroll;
            h.ui.windows.rynth_settings.scroll += bottom - top - 24.0;
            h.frame(state);
            h.frame(state);
            if h.ui.windows.rynth_settings.scroll <= before + 1.0 {
                break;
            }
        }
    }
    h.ui.windows.close(WindowId::RynthSettings);
}

/// Every tooltip of RynthSuite's windows.
fn every_tip() -> (Vec<Tip>, Arc<Art>) {
    let state = in_world();
    let (mut h, art) = harness();
    h.frame(&state);
    let mut seen = Vec::new();
    // Rows held for want of a character, then each with the port's own note.
    settings_tips(&mut h, &state, &mut seen);
    super::rynth_settings::fed(&mut h);
    settings_tips(&mut h, &state, &mut seen);
    for (name, id) in [
        ("rynthai", WindowId::RynthAi),
        ("navigation", WindowId::Navigation),
        ("monsters", WindowId::Monsters),
        ("items", WindowId::Items),
        ("loot-editor", WindowId::LootEditor),
    ] {
        open(&mut h, &state, name);
        let r = rect_of(&h, id);
        sweep(&mut h, &state, r, 14.0, &mut seen);
        h.ui.windows.close(id);
        h.frame(&state);
    }
    (seen, art)
}

/// Whether one of `lines` goes on with the sentence of the line before: it starts in lower case,
/// or the line before ends on a comma or an open bracket.
fn splits_sentence(lines: &[String]) -> bool {
    lines.windows(2).any(|w| {
        w[0].trim_end().ends_with([',', ';', '('])
            || w[1].chars().next().is_some_and(char::is_lowercase)
    })
}

#[test]
fn a_tooltip_line_that_goes_on_with_the_sentence_before_is_a_split_sentence() {
    let lines = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert!(splits_sentence(&lines(&[
        "Monsters inside it also",
        "count as in combat."
    ])));
    assert!(splits_sentence(&lines(&[
        "tabs (Main, Monsters, Gear, Buffs,",
        "Route, Loot)."
    ])));
    assert!(!splits_sentence(&lines(&[
        "Meta state: Default",
        "Click: why, in chat."
    ])));
    assert_eq!(
        paragraphs("Monsters inside it also\ncount."),
        ["Monsters inside it also count."]
    );
}

#[test]
fn every_rynthsuite_tooltip_flows_as_paragraphs_at_both_scales() {
    let (tips, art) = every_tip();
    assert!(tips.len() > 300, "only {} tooltips found", tips.len());
    let mut faults = Vec::new();
    for (title, lines) in &tips {
        let text: Vec<String> = lines
            .iter()
            .filter(|l| *l != TOOLTIP_GAP)
            .cloned()
            .collect();
        // Each two paragraphs a gap apart where one runs over a line, but a list's entries.
        let mut list = DrawList::default();
        let p = Painter {
            list: &mut list,
            art: &art,
            scale: 1.0,
            screen: (1920.0, 1080.0),
            fade: 1.0,
        };
        if tooltip_spaced(&p, text.clone()) != *lines {
            faults.push(format!("{title}: paragraphs not spaced apart in {lines:?}"));
        }
        // A line break inside a sentence, within a line or between two of them.
        if text.iter().any(|l| l.contains('\n')) || splits_sentence(&text) {
            faults.push(format!(
                "{title}: a line break inside a sentence in {lines:?}"
            ));
        }
        for scale in [1.0, 2.0] {
            let mut list = DrawList::default();
            let p = Painter {
                list: &mut list,
                art: &art,
                scale,
                screen: (1920.0 * scale, 1080.0 * scale),
                fade: 1.0,
            };
            if let Some(early) = tooltip_early_break(&p, title, lines) {
                faults.push(format!("{title} at scale {scale}: {early}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert!(
        tips.iter()
            .any(|(t, l)| t == "Monster Range"
                && l.iter().any(|l| l.contains("in combat for buffing"))),
        "Monster Range's tooltip is one paragraph"
    );
}

/// Not a claim: an instrument that draws a few RynthSuite tooltips (Monster Range, Ammo to Make
/// and Weapons Back After Heals) at `PYREAL_UI_SCALE` (default 1),
/// into `<PYREAL_UI_SHOTS>/rynth-tip-<name>-<scale>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_rynthsuite_tooltips_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let scale: f32 = std::env::var("PYREAL_UI_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let state = in_world();
    let fresh = || {
        let (mut h, art) = harness();
        h.ui.windows.rynth_unported = crate::ui_shots::unported();
        h.ui.options.scale = Some(scale);
        h.screen = if scale > 1.0 {
            (2560.0, 1440.0)
        } else {
            (1920.0, 1080.0)
        };
        h.frame(&state);
        (h, art)
    };
    let shot = |h: &Harness, art: &Art, win: Rect, name: &str| {
        let part = Rect::new(win.x - 8.0, win.y - 8.0, win.w + 16.0, win.h + 16.0);
        crate::ui_shots::write_part(
            &dir.join(format!("rynth-tip-{name}-{scale}.png")),
            h,
            art,
            Some(part),
        );
    };
    for (tab, id, name) in [
        (
            "Ranges",
            "ranges/standard-ranges-yards/monster-range box",
            "monster-range",
        ),
        (
            "Combat",
            "combat/missile-ammo-crafting/ammo-to-make",
            "ammo-to-make",
        ),
        (
            "General",
            "general/between-fights/weapons-back-after-heals",
            "weapons-back",
        ),
    ] {
        let (mut h, art) = fresh();
        open(&mut h, &state, "rynth-settings");
        super::rynth_settings::fed(&mut h);
        h.frame(&state);
        let at = control(&h, &format!("tab {tab}")).expect("the tab");
        click_rect(&mut h, &state, at);
        let win = rect_of(&h, WindowId::RynthSettings);
        // Scrolled until the row is in the upper part of the window, its tooltip below it.
        for _ in 0..40 {
            let r = control(&h, id).expect("the row");
            if r.y < win.y + win.h * 0.4 {
                break;
            }
            h.ui.windows.rynth_settings.scroll += r.y - (win.y + win.h * 0.3);
            h.frame(&state);
            h.frame(&state);
        }
        let r = control(&h, id).expect("the row");
        h.move_to(at.right() + 40.0 * scale, r.y + r.h / 2.0);
        h.frame(&state);
        h.frame(&state);
        shot(&h, &art, win, name);
    }
}
