//! A question is in front of every window until it is answered, popped-out windows too, whole on
//! the screen, and Escape answers the one in front first.

use pyreal_client_contract::view::{ShopRow, ShopView};
use pyreal_client_contract::window::PopoutEvent;
use pyreal_client_model::vendor::UNFINISHED_TRANSACTIONS;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{GameState, Prompt};
use pyreal_horizon::ui::input::{vk, Question};
use pyreal_horizon::ui::panels::popout::{host_id, Host, Pane};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::Harness;

/// The game window's corner on the desktop, and a popped-out window's in the game's window.
const GAME_AT: (i32, i32) = (100, 100);
const OVER: (f32, f32) = (500.0, 200.0);

fn prompt(id: u64, text: &str, modal: bool) -> Prompt {
    Prompt {
        id,
        text: text.into(),
        question: true,
        modal,
        waiting: 0,
        offer: None,
    }
}

/// A vendor's shop with a row on the Sell list, and `prompts` up.
fn shopping(prompts: Vec<Prompt>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "127.0.0.1:9000".into(),
        player_id: Some(ObjectId(0x5000_0001)),
        shop: Some(ShopView {
            open: true,
            vendor: Some(ObjectId(0x7000_0001)),
            sell_list: vec![ShopRow {
                item: ObjectId(0x8000_0001),
                name: "Jewel".into(),
                amount: 1,
                ..ShopRow::default()
            }],
            ..ShopView::default()
        }),
        prompts,
        ..GameState::default()
    }
}

/// The shop, and the shop with its question up.
pub(crate) fn shop_and_question() -> (GameState, GameState) {
    (shopping(Vec::new()), leaving())
}

fn leaving() -> GameState {
    shopping(vec![prompt(1, UNFINISHED_TRANSACTIONS, false)])
}

fn started() -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.popouts_offered = true;
    h.ui.options.shop_opens_inventory = false;
    h.move_to(5.0, 5.0);
    h
}

/// A frame with each popped-out window `scale` of its pixels to one of the game's, its corner over
/// [`OVER`] of the game's window.
pub(crate) fn frame_at(h: &mut Harness, s: &GameState, scale: f64) -> Outcome {
    h.ui.panes.game_origin = Some(GAME_AT);
    #[allow(clippy::cast_possible_truncation)] // LINT-OK: a place on the desktop.
    let corner = |at: f32| (f64::from(at) * scale) as i32;
    for pane in h.ui.panes.by_id.values_mut() {
        pane.host = Some(Host {
            size: pane.size,
            pixels_per_unit: scale,
            origin: Some((GAME_AT.0 + corner(OVER.0), GAME_AT.1 + corner(OVER.1))),
            screen: None,
            in_front: true,
        });
    }
    h.frame(s)
}

fn settle(h: &mut Harness, s: &GameState) {
    for _ in 0..4 {
        frame_at(h, s, 1.0);
    }
}

fn front(h: &Harness) -> Question {
    h.input.questions_last.last().expect("a question").clone()
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn within(r: Rect, screen: (f32, f32)) -> bool {
    r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.0 && r.bottom() <= screen.1
}

fn shop_pane(h: &mut Harness) -> &mut Pane {
    h.ui.panes.by_id.get_mut(&WindowId::Vendor).expect("out")
}

/// The Shop window popped out over the middle of the game's window, where the question stands.
pub(crate) fn popped_shop(s: &GameState) -> Harness {
    let mut h = started();
    settle(&mut h, &shopping(Vec::new()));
    h.ui.windows.pop_out(WindowId::Vendor);
    settle(&mut h, &shopping(Vec::new()));
    settle(&mut h, s);
    h
}

fn heard(h: &mut Harness, event: PopoutEvent) {
    h.ui.popout_heard(host_id(WindowId::Vendor).expect("its number"), event, 0);
}

/// A press and its release on the popped-out Shop window at `at` of the game's: what it did.
fn press_on_shop(h: &mut Harness, s: &GameState, at: (f32, f32)) -> Outcome {
    heard(
        h,
        PopoutEvent::PointerMoved {
            x: f64::from(at.0 - OVER.0),
            y: f64::from(at.1 - OVER.1),
        },
    );
    frame_at(h, s, 1.0);
    let mut did = Outcome::default();
    for pressed in [true, false] {
        heard(h, PopoutEvent::Button { button: 0, pressed });
        let out = frame_at(h, s, 1.0);
        did.answers.extend(out.answers);
        did.requests.extend(out.requests);
    }
    did
}

#[test]
fn a_question_is_over_the_shop_and_stays_over_a_window_raised_since() {
    let s = leaving();
    let mut h = started();
    settle(&mut h, &s);
    let asked = front(&h);
    h.ui.windows.open(WindowId::Inventory, h.ui.time - 1.0);
    let mut inventory = h.ui.windows.state(WindowId::Inventory);
    inventory.pos = Some((asked.rect.x - 60.0, asked.rect.y - 60.0));
    h.ui.windows.set_state(WindowId::Inventory, inventory);
    settle(&mut h, &s);
    // A press beside the question raises the Inventory; the question is still the last thing drawn.
    h.move_to(asked.rect.x - 30.0, asked.rect.y + 40.0);
    h.press();
    h.frame(&s);
    h.release();
    settle(&mut h, &s);
    let top = h.ui.windows.rects(1.0).last().map(|(w, _)| *w);
    assert_eq!(top, Some(WindowId::Inventory));
    let asked = front(&h);
    let later = h.list.quads[asked.quads.end..]
        .iter()
        .filter(|q| q.dst.intersect(&asked.rect).is_some())
        .count();
    assert_eq!(later, 0, "nothing is drawn over the question");
    // And its button has the press.
    let no = centre(asked.buttons[1]);
    h.move_to(no.0, no.1);
    h.press();
    let out = h.frame(&s);
    assert_eq!(out.answers, [(1, false)]);
}

#[test]
fn a_question_is_drawn_on_a_popped_out_window_over_its_place() {
    let s = leaving();
    for scale in [1.0, 2.0f32] {
        let mut h = popped_shop(&shopping(Vec::new()));
        let before = shop_pane(&mut h).list.quads.len();
        for _ in 0..3 {
            frame_at(&mut h, &s, f64::from(scale));
        }
        let asked = front(&h);
        let drawn = h.list.quads[asked.quads.clone()].to_vec();
        let pane = shop_pane(&mut h);
        let on_pane = &pane.list.quads[pane.list.quads.len() - drawn.len()..];
        assert!(before > 0 && !drawn.is_empty());
        for (game, pane) in drawn.iter().zip(on_pane) {
            assert_eq!(game.tex, pane.tex);
            let at = (
                (game.dst.x - OVER.0) * scale,
                (game.dst.y - OVER.1) * scale,
                game.dst.w * scale,
            );
            let near = |a: f32, b: f32| (a - b).abs() < 0.01;
            assert!(
                near(pane.dst.x, at.0) && near(pane.dst.y, at.1) && near(pane.dst.w, at.2),
                "{:?} at {scale} from {:?}",
                pane.dst,
                game.dst
            );
        }
    }
}

#[test]
fn a_popped_out_window_away_from_a_question_shows_none_of_it() {
    let mut h = popped_shop(&shopping(Vec::new()));
    let away = |h: &mut Harness, s: &GameState| {
        h.ui.panes.game_origin = Some((-5000, 0));
        h.frame(s);
        h.ui.panes.by_id[&WindowId::Vendor].list.quads.len()
    };
    let without = away(&mut h, &shopping(Vec::new()));
    away(&mut h, &leaving());
    assert_eq!(away(&mut h, &leaving()), without);
}

#[test]
fn a_press_on_the_question_over_a_popped_out_window_answers_it() {
    for (button, yes) in [(0, true), (1, false)] {
        let s = leaving();
        let mut h = popped_shop(&s);
        let at = centre(front(&h).buttons[button]);
        let out = press_on_shop(&mut h, &s, at);
        assert_eq!(out.answers, [(1, yes)]);
        assert_eq!(h.input.mouse, (5.0, 5.0), "the game's own pointer is back");
        assert_eq!(h.input.down, [false; 3]);
    }
}

#[test]
fn a_press_beside_the_question_is_still_the_popped_out_window_s() {
    let s = leaving();
    let mut h = popped_shop(&s);
    let shop = shop_pane(&mut h).size;
    let sell = (OVER.0 + 40.0, OVER.1 + 20.0);
    assert!(shop.0 > 600 && !front(&h).rect.contains(sell.0, sell.1));
    let out = press_on_shop(&mut h, &s, sell);
    assert!(out.answers.is_empty());
    assert!(!h.input.questions_last.is_empty());
}

#[test]
fn escape_answers_the_question_before_it_closes_a_window() {
    let s = leaving();
    let mut h = started();
    settle(&mut h, &s);
    assert!(h.ui.wants_escape);
    h.input.keys.push(vk::ESCAPE);
    let out = h.frame(&s);
    assert_eq!(out.answers, [(1, false)]);
    assert!(h.ui.windows.is_open(WindowId::Vendor), "the Shop is open");
    h.input.keys.push(vk::ESCAPE);
    h.frame(&shopping(Vec::new()));
    h.input.keys.push(vk::ESCAPE);
    h.frame(&shopping(Vec::new()));
    assert!(!h.ui.windows.is_open(WindowId::Vendor), "then the window's");
}

#[test]
fn escape_pressed_in_a_popped_out_window_answers_the_question() {
    let s = leaving();
    let mut h = popped_shop(&s);
    heard(&mut h, PopoutEvent::Focused);
    assert!(h.ui.panes.takes_key(vk::ESCAPE, false).is_none());
    settle(&mut h, &shopping(Vec::new()));
    assert!(h.ui.panes.takes_key(vk::ESCAPE, false).is_some());
}

#[test]
fn of_two_questions_the_one_in_front_takes_the_keys_and_the_presses() {
    for modal in [false, true] {
        let s = shopping(vec![
            prompt(1, "First?", modal),
            prompt(2, "Second?", modal),
        ]);
        let mut h = started();
        settle(&mut h, &s);
        let (behind, front) = (h.input.questions_last[0].clone(), front(&h));
        assert!(behind.rect.intersect(&front.rect).is_some());
        h.input.keys.push(vk::ESCAPE);
        assert_eq!(h.frame(&s).answers, [(2, false)], "Escape, modal {modal}");
        settle(&mut h, &s);
        let yes = centre(front.buttons[0]);
        h.move_to(yes.0, yes.1);
        h.press();
        assert_eq!(h.frame(&s).answers, [(2, true)], "a press, modal {modal}");
    }
}

#[test]
fn every_question_is_whole_on_a_small_screen() {
    let many = (1..12u64).map(|i| prompt(i, UNFINISHED_TRANSACTIONS, false));
    let s = shopping(many.collect());
    for screen in [(1440.0, 1080.0), (1024.0, 600.0), (800.0, 600.0)] {
        let mut h = started();
        h.screen = screen;
        settle(&mut h, &s);
        assert_eq!(h.input.questions_last.len(), 11);
        for q in &h.input.questions_last {
            assert!(within(q.rect, screen), "{:?} on {screen:?}", q.rect);
            assert!(q.buttons.iter().all(|b| within(*b, screen)));
        }
    }
}

#[test]
fn a_modal_question_takes_the_presses_beside_it_on_a_popped_out_window() {
    let modal = shopping(vec![prompt(1, "Are you sure?", true)]);
    let tab = |h: &Harness| h.ui.windows.rects(1.0).len();
    let mut h = popped_shop(&modal);
    let before = tab(&h);
    let out = press_on_shop(&mut h, &modal, (OVER.0 + 40.0, OVER.1 + 20.0));
    assert!(out.answers.is_empty() && out.requests.is_empty());
    assert_eq!(tab(&h), before);
    assert!(!h.input.questions_last.is_empty());
}

#[test]
fn a_script_s_window_hears_nothing_done_on_a_question_over_it() {
    const SCRIPT: u32 = 5_000;
    let s = leaving();
    let mut h = popped_shop(&s);
    let asked = h.input.questions_last.clone();
    let host = h.ui.panes.by_id[&WindowId::Vendor].host;
    h.ui.panes.scripts.entry(SCRIPT).or_default().host = host;
    let moved = |at: (f32, f32)| PopoutEvent::PointerMoved {
        x: f64::from(at.0 - OVER.0),
        y: f64::from(at.1 - OVER.1),
    };
    let press = |pressed| PopoutEvent::Button { button: 0, pressed };
    let mut hear = |event| h.ui.panes.script_heard(SCRIPT, event, 0, &asked);
    let beside = moved((OVER.0 + 20.0, OVER.1 + 10.0));
    assert_eq!(hear(beside), Some(beside));
    assert_eq!(hear(press(true)), Some(press(true)));
    assert_eq!(hear(press(false)), Some(press(false)));
    let yes = moved(centre(asked[0].buttons[0]));
    assert_eq!(hear(yes), Some(PopoutEvent::PointerLeft));
    assert_eq!(hear(press(true)), None);
    let out = h.frame(&s);
    assert_eq!(out.answers, [(1, true)], "the question has it");
}
