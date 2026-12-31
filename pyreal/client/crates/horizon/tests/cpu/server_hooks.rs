//! What a custom server's module reaches outside its window: rows in an item's menu, links in the
//! chat, words put on the chat line, and the commands the player types.

use std::cell::RefCell;
use std::rc::Rc;

use pyreal_client_contract::chat::entry::EntryAction;
use pyreal_client_contract::view::DropTarget;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState, Item};
use pyreal_horizon::ui::kit::Drop;
use pyreal_horizon::ui::panels::servers::asks::Asks;
use pyreal_horizon::ui::panels::servers::{hollowtide, About, Server};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::Harness;

pub(crate) const ME: ObjectId = ObjectId(0x5000_0001);
const SWORD: ObjectId = ObjectId(0x8000_0401);
const LINK: &str = "[Sword #1234567]";

/// What the module was told, and the words it has for the chat line.
#[derive(Debug, Default)]
struct Told {
    typed: Vec<String>,
    paste: Option<String>,
}

#[derive(Debug)]
struct Hooked(Rc<RefCell<Told>>);

impl Server for Hooked {
    fn about(&self) -> &'static About {
        &hollowtide::ABOUT
    }

    fn typed(&mut self, line: &str, _now: f64, _asks: &mut Asks) {
        self.0.borrow_mut().typed.push(line.to_owned());
    }

    fn item_acts(&self, _state: &GameState, _item: &Item) -> Vec<(u32, &'static str)> {
        vec![(1, "Lock"), (2, "Link in Chat")]
    }

    fn item_act(&mut self, which: u32, item: &Item, _: f64, _: &mut Asks) -> Option<String> {
        self.0.borrow_mut().paste = (which == 2).then(|| format!("[{} #1234567]", item.name));
        (which == 1).then(|| format!("/lockitem 0x{:08X}", item.id.0))
    }

    fn chat_links(&self, text: &str) -> Vec<(usize, usize, String)> {
        let at = text.find(LINK).map(|b| text[..b].chars().count());
        let own = at.map(|s| (s, s + LINK.len(), "/itemlink show 1234567".to_owned()));
        // One past the line's end, which is left out.
        own.into_iter()
            .chain([(3, 9_999, "/never".to_owned())])
            .collect()
    }

    fn paste(&mut self) -> Option<String> {
        self.0.borrow_mut().paste.take()
    }
}

/// In the world on Hollowtide with a sword in the pack, the module's hooks in place.
fn hooked() -> (Harness, GameState, Rc<RefCell<Told>>) {
    let state = GameState {
        in_world: true,
        name: "Tester".into(),
        address: "server.example:9000".into(),
        server_id: Some(hollowtide::ID.into()),
        player_id: Some(ME),
        pack: vec![Item {
            id: SWORD,
            name: "Sword".into(),
            ..Item::default()
        }],
        ..GameState::default()
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    let told = Rc::default();
    let server = Hooked(Rc::clone(&told));
    h.ui.windows.server_window.fill(Box::new(server));
    (h, state, told)
}

pub(crate) fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<Outcome> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut outs = vec![h.frame(state)];
    h.press();
    outs.push(h.frame(state));
    h.release();
    outs.extend((0..3).map(|_| h.frame(state)));
    outs
}

/// The rows of the sword's menu, opened with a right click, top to bottom.
pub(crate) fn menu(h: &mut Harness, state: &GameState) -> Vec<Rect> {
    h.ui.windows.open(WindowId::Inventory, -1.0);
    h.frame(state);
    h.frame(state);
    let mut slots = h.ui.drops.iter().rev();
    let slot = slots.find(|(_, t)| {
        matches!(t, Some(Drop::Target(DropTarget::ItemListSlot { index: 0, container, .. }))
            if *container == ME)
    });
    let r = slot.expect("the sword's slot").0;
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(state);
    h.input.down[1] = true;
    h.input.pressed[1] = true;
    h.frame(state);
    h.input.down[1] = false;
    h.input.released[1] = true;
    h.frame(state);
    assert!(h.ui.windows.item_menu.is_some(), "the menu is open");
    let nav = &h.input.nav.last;
    let top = nav.layers.len();
    let rows = nav.targets.iter().filter(|t| t.layer == top);
    let mut rows: Vec<Rect> = rows.map(|t| t.rect).filter(|r| r.w > 100.0).collect();
    rows.sort_by(|a, b| a.y.total_cmp(&b.y));
    rows
}

pub(crate) fn said(outs: &[Outcome]) -> Vec<&str> {
    outs.iter()
        .flat_map(|o| &o.chat)
        .map(String::as_str)
        .collect()
}

#[test]
fn a_server_s_rows_come_last_in_an_item_s_menu_and_send_their_line() {
    let (mut h, state, _) = hooked();
    let rows = menu(&mut h, &state);
    let outs = click(&mut h, &state, rows[rows.len() - 2]);
    assert_eq!(said(&outs), ["/lockitem 0x80000401"]);
    assert!(h.ui.windows.item_menu.is_none(), "the menu closed");

    // On a server with no window here the menu is the game's own.
    let elsewhere = GameState {
        server_id: None,
        ..state
    };
    let mut h = Harness::with_built_in_art();
    h.frame(&elsewhere);
    assert_eq!(menu(&mut h, &elsewhere).len(), rows.len() - 2);
}

#[test]
fn a_server_s_words_go_on_the_chat_line_once_and_are_not_sent() {
    let (mut h, state, _) = hooked();
    let rows = menu(&mut h, &state);
    let outs = click(&mut h, &state, *rows.last().expect("rows"));
    assert!(said(&outs).is_empty(), "nothing is sent");
    let drafts: Vec<&String> = outs
        .iter()
        .flat_map(|o| &o.requests)
        .filter_map(|r| match r {
            UiRequest::ChatEntry {
                text,
                action: EntryAction::Draft,
                ..
            } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(drafts, [LINK]);
}

#[test]
fn a_server_s_link_in_a_player_s_line_sends_its_line_on_a_click() {
    let (mut h, mut state, told) = hooked();
    let speech = ChatLine {
        chat_type: 2,
        text: format!("Borin says, \"é {LINK}!\""),
        window: 0,
    };
    state.new_chat = vec![speech];
    let quiet = h.frame(&state);
    state.new_chat.clear();
    h.frame(&state);
    assert!(quiet.chat.is_empty(), "nothing goes without a click");
    assert_eq!(h.ui.hud.log.control("Say: /never"), None);
    let at = h.ui.hud.log.control("Say: /itemlink show 1234567");
    let outs = click(&mut h, &state, at.expect("the link"));
    assert_eq!(said(&outs), ["/itemlink show 1234567"]);
    assert_eq!(told.borrow().typed, ["/itemlink show 1234567"]);
}
