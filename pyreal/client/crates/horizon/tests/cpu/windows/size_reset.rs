//! A double-click on a window's title bar or a held edge gives it its own size again, docked and
//! popped out; how far each window goes; and the words that scroll where a pane is short of them.

use pyreal_client_contract::window::PopoutEvent;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::panels::{places, sizes, WindowId};

use super::popout::{hosted_frame, pane, pane_events, popped};
use super::sized_pages::{opened, pages, window, Page};
use crate::Harness;

/// The windows of [`pages`], each with the first page that shows it.
fn windows() -> Vec<Page> {
    let mut all: Vec<Page> = Vec::new();
    for page in pages() {
        if all.iter().all(|p| p.id != page.id) {
            all.push(page);
        }
    }
    assert_eq!(all.len(), 10);
    all
}

fn page(name: &str) -> Page {
    let page = pages().into_iter().find(|p| p.name == name);
    page.unwrap_or_else(|| panic!("no page {name}"))
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0
}

fn double_click(h: &mut Harness, state: &GameState, at: (f32, f32)) {
    h.move_to(at.0, at.1);
    h.frame(state);
    for double in [false, true] {
        h.press();
        h.input.double = double;
        h.frame(state);
        h.release();
        h.frame(state);
    }
    h.frame(state);
}

fn drag(h: &mut Harness, state: &GameState, from: (f32, f32), to: (f32, f32)) {
    h.move_to(from.0, from.1);
    h.frame(state);
    h.press();
    h.frame(state);
    h.move_to(to.0, to.1);
    h.frame(state);
    h.frame(state);
    h.release();
    h.frame(state);
}

/// A size of window `id` that is neither its own nor its least.
fn other(id: WindowId) -> (f32, f32) {
    let (w, h) = id.geometry().0;
    let wide = if id == WindowId::Options { w } else { w + 60.0 };
    (wide, h + 40.0)
}

#[test]
fn a_double_click_on_the_title_or_an_edge_gives_each_window_its_own_size() {
    for page in windows() {
        let id = page.id;
        let own = window(&opened(&page, 1.0, None), id);
        type At = fn(Rect) -> (f32, f32);
        let places: [(&str, At); 5] = [
            ("title", |r| (r.x + r.w * 0.3, r.y + 12.0)),
            ("foot", |r| (r.x + r.w / 2.0, r.bottom() - 2.0)),
            ("corner", |r| (r.right() - 3.0, r.bottom() - 3.0)),
            ("right", |r| (r.right() - 2.0, r.y + r.h / 2.0)),
            ("left", |r| (r.x + 2.0, r.y + r.h / 2.0)),
        ];
        // Settings is held by its foot alone.
        let held = if id == WindowId::Options { 3 } else { 5 };
        for (what, at) in &places[..held] {
            let mut h = opened(&page, 1.0, Some(other(id)));
            let was = window(&h, id);
            assert!(!near(was.h, own.h), "{id:?}");
            double_click(&mut h, &page.state, at(was));
            let now = window(&h, id);
            assert!(
                near(now.w, own.w) && near(now.h, own.h),
                "{id:?} by its {what}: {now:?}, not {own:?}"
            );
            assert_eq!(h.ui.windows.sizes.kept(id), None, "{id:?} by its {what}");
            if *what == "left" {
                assert!(near(now.right(), was.right()), "{id:?}: its right stays");
            }
        }
    }
}

#[test]
fn one_click_and_a_double_click_inside_leave_the_size() {
    let page = page("allegiance");
    let size = other(page.id);
    let mut h = opened(&page, 1.0, Some(size));
    let r = window(&h, page.id);
    for at in [
        (r.x + r.w * 0.3, r.y + 12.0),
        (r.right() - 3.0, r.bottom() - 3.0),
    ] {
        drag(&mut h, &page.state, at, at);
        assert!(near(window(&h, page.id).w, size.0));
    }
    double_click(&mut h, &page.state, (r.x + r.w / 2.0, r.y + 70.0));
    let now = window(&h, page.id);
    assert!(near(now.w, size.0) && near(now.h, size.1));
    // The close button closes, and the size is as it was when the window is opened again.
    double_click(&mut h, &page.state, (r.right() - 14.0, r.y + 13.0));
    assert!(!h.ui.windows.is_open(page.id));
    assert!(h.ui.windows.sizes.kept(page.id).is_some());
}

#[test]
fn a_double_click_gives_a_popped_out_window_its_own_size() {
    for id in [WindowId::Inventory, WindowId::Journal, WindowId::Examine] {
        let state = page("examine-item").state;
        let mut h = Harness::with_built_in_art();
        h.ui.popouts_offered = true;
        h.frame(&state);
        popped(&mut h, &state, id);
        #[allow(clippy::cast_precision_loss)]
        let size = |h: &mut Harness| {
            let (w, ht) = pane(h, id).size;
            (w as f32, ht as f32)
        };
        let own = size(&mut h);
        let (w, ht) = other(id);
        for at in [(w * 0.3, 12.0), (w - 3.0, ht - 3.0)] {
            h.ui.windows.sizes.give(id, Some((w, ht)));
            hosted_frame(&mut h, &state);
            hosted_frame(&mut h, &state);
            assert_eq!(size(&mut h), (w, ht), "{id:?}");
            let button = |pressed| PopoutEvent::Button { button: 0, pressed };
            let moved = PopoutEvent::PointerMoved {
                x: f64::from(at.0),
                y: f64::from(at.1),
            };
            let twice = [
                moved,
                button(true),
                button(false),
                button(true),
                button(false),
            ];
            pane_events(&mut h, &state, id, &twice);
            hosted_frame(&mut h, &state);
            assert_eq!(size(&mut h), own, "{id:?} at {at:?}");
            assert_eq!(h.ui.windows.sizes.kept(id), None);
        }
    }
}

#[test]
fn a_corner_takes_each_window_from_its_least_to_where_more_width_shows_nothing_more() {
    for page in windows() {
        let id = page.id;
        let corner = |r: Rect| (r.right() - 3.0, r.bottom() - 3.0);
        let mut h = opened(&page, 1.0, None);
        let own = window(&h, id);
        drag(&mut h, &page.state, corner(own), (own.x, own.y));
        let small = window(&h, id);
        let least = sizes::least(id).expect("sized");
        assert!(near(small.w, least.0) && near(small.h, least.1), "{id:?}");
        drag(&mut h, &page.state, corner(small), (5000.0, 5000.0));
        let large = window(&h, id);
        assert!(near(large.bottom(), h.screen.1), "{id:?}: {large:?}");
        assert!(large.right() < h.screen.0, "{id:?}: {large:?}");
        if id == WindowId::Options {
            assert!(near(large.w, own.w), "Settings has one width");
        } else {
            assert!(large.w >= own.w + 100.0, "{id:?}: {large:?}");
        }
    }
}

#[test]
fn each_window_s_size_comes_back_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("pyreal-ten-sizes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder of the test's own");
    let state = super::sizes::carrying();
    let session = || {
        let mut h = Harness::with_built_in_art();
        h.ui.hud.settings_dir = Some(dir.clone());
        for _ in 0..4 {
            h.frame(&state);
        }
        h
    };
    let ids: Vec<WindowId> = windows().iter().map(|p| p.id).collect();
    let mut h = session();
    for &id in &ids {
        h.ui.windows.sizes.give(id, Some(other(id)));
    }
    h.frame(&state);
    h.ui.windows.keep_places_now();
    let file = dir.join(places::file_name(&state.address, &state.name));
    let text = std::fs::read_to_string(file).expect("kept");
    let lines = text.lines().filter(|l| l.starts_with("size\t")).count();
    assert_eq!(lines, ids.len(), "{text}");
    let h = session();
    for id in ids {
        assert_eq!(h.ui.windows.sizes.shown(id, false), other(id), "{id:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What is drawn inside the pane that ends at the right of `page` at its least, wheeled to its
/// end: whether the wheel moved it.
fn wheels(name: &str, at: (f32, f32), scrolls: bool) {
    let page = page(name);
    let least = sizes::least(page.id);
    let mut h = opened(&page, 1.0, least);
    let r = window(&h, page.id);
    h.move_to(r.x + r.w * at.0, r.y + r.h * at.1);
    h.frame(&page.state);
    let look = |h: &Harness| -> Vec<(u32, u32)> {
        h.list
            .quads
            .iter()
            .filter(|q| q.clip.is_some() && q.dst.x > r.x + r.w / 2.0)
            .map(|q| (q.dst.x.to_bits(), q.dst.y.to_bits()))
            .collect()
    };
    let before = look(&h);
    for _ in 0..20 {
        h.input.wheel = -1.0;
        h.frame(&page.state);
    }
    h.frame(&page.state);
    assert_eq!(look(&h) != before, scrolls, "{name}");
}

#[test]
fn a_pane_too_short_for_its_words_scrolls() {
    wheels("spell-chosen", (0.75, 0.6), true);
    wheels("contract-chosen", (0.75, 0.75), true);
    wheels("research", (0.75, 0.6), true);
    wheels("spawns", (0.75, 0.6), false);
}
