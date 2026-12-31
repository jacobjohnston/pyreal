//! Dark Destiny's window in the world: what it asks for, its Overview, and the fellowships in
//! the Social window. The lines are worded as its public source words them.

use std::cell::RefCell;
use std::rc::Rc;

use pyreal_client_contract::view::{FellowEntry, FellowshipView};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::servers::asks::{Asks, Want};
use pyreal_horizon::ui::panels::servers::dark_destiny::{DarkDestiny, ABOUT, ID};
use pyreal_horizon::ui::panels::servers::shell::{Card, View};
use pyreal_horizon::ui::panels::servers::{About, Heard, Page, Server};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::Harness;

/// The server's module, held by the test too.
#[derive(Debug)]
struct Held(Rc<RefCell<DarkDestiny>>);

impl Server for Held {
    fn about(&self) -> &'static About {
        &ABOUT
    }
    fn wants(&self, page: Page) -> Vec<Want> {
        self.0.borrow().wants(page)
    }
    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        self.0.borrow().cards(state, asks)
    }
    fn pressed(&mut self, which: u32, v: &mut View<'_, '_, '_>) {
        self.0.borrow_mut().pressed(which, v);
    }
    fn under_cards(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        self.0.borrow_mut().under_cards(v, r);
    }
    fn answered(&mut self, heard: Heard<'_>) -> bool {
        self.0.borrow_mut().answered(heard)
    }
    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().hear(line, now, asks);
    }
    fn follow(&mut self, state: &GameState, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().follow(state, now, asks);
    }
}

const RATED: &str = "Active pet: Wasp, device=Wasp Essence, grants CritDamage\r\n\
    Dmg:  total 8 | gear 5 | pet 3\r\n\
    DRR:  total 5 | gear 5 | pet 0\r\n\
    Crit: total 3 | gear 0 | pet 3\r\n\
    CD:   total 6 | gear 6 | pet 0\r\n\
    CDR:  total 2 | gear 2 | pet 0\r\n";
const OWN: [&str; 4] = [
    "Ashmere Expedition (3/10) - join requests: leader approval required",
    "  Corvane Ashmere (Leader)",
    "  Maelis Thorne",
    "  Marrec Dunholt",
];
const LIST: [&str; 5] = [
    "Active fellowships (4):",
    "  Ashmere Expedition - 7/10 members, landblock 0xC6A9, join: ask",
    "  Mine Regulars - 10/10 members, landblock 0x01C9, join: ask",
    "  Olthoi Hunters - 4/10 members, landblock 0xCE95, join: allow",
    "  Quiet Company - 3/10 members, landblock 0xA9B4, join: deny",
];
pub(crate) const ASKING: &str = "Corwin Vael (level 71) is asking to join your fellowship. \
    Type /fcmd accept Corwin Vael or /fcmd decline Corwin Vael within 15 seconds.";

/// Dark Destiny's window, open in the world.
pub(crate) struct Shown {
    pub h: Harness,
    pub state: GameState,
    module: Rc<RefCell<DarkDestiny>>,
    /// The commands sent and not looked at yet.
    said: Vec<String>,
}

/// The commands the interface sends in a frame, the window's asks and the player's.
fn commands(out: &Outcome) -> Vec<String> {
    let asked = out.requests.iter().filter_map(|r| match r {
        UiRequest::ChatLine { text, .. } | UiRequest::ChatLineOnBehalf { text, .. } => {
            Some(text.clone())
        }
        _ => None,
    });
    asked.chain(out.chat.iter().cloned()).collect()
}

impl Shown {
    pub fn new(mut h: Harness) -> Self {
        let state = GameState {
            in_world: true,
            connected: true,
            name: "Corvane Ashmere".into(),
            level: 84,
            address: "darkdestiny.example:9000".into(),
            server_id: Some(ID.into()),
            player_id: Some(ObjectId(0x5000_0001)),
            ..GameState::default()
        };
        h.frame(&state);
        let module = Rc::new(RefCell::new(DarkDestiny::default()));
        let held = Box::new(Held(module.clone()));
        h.ui.windows.server_window.fill(held);
        let mut shown = Self {
            h,
            state,
            module,
            said: Vec::new(),
        };
        // The sign-in's own ask for the quests, which this server may have off.
        while shown.sent(0) != ["/myquests"] {
            assert!(shown.h.ui.time < 30.0, "the quests are asked for");
            shown.frames(1);
        }
        shown.says(&["The command \"myquests\" is not currently enabled on this server."]);
        shown
    }

    /// The character in a fellowship of three, led by `leader`.
    pub fn in_fellowship(&mut self, leader: u32) {
        let member = |id, name: &str| FellowEntry {
            id: ObjectId(id),
            name: name.into(),
            ..FellowEntry::default()
        };
        self.state.fellowship_view = Some(FellowshipView {
            name: "Ashmere Expedition".into(),
            leader: ObjectId(leader),
            members: vec![
                member(0x5000_0001, "Corvane Ashmere"),
                member(0x5000_0002, "Maelis Thorne"),
                member(0x5000_0003, "Marrec Dunholt"),
            ],
            ..FellowshipView::default()
        });
    }

    pub fn open(&mut self, id: WindowId) {
        self.h.ui.windows.open(id, 0.0);
        self.frames(1);
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let out = self.h.frame(&self.state);
            self.said.extend(commands(&out));
        }
    }

    /// The commands sent since the last look and for `seconds` more.
    fn sent(&mut self, seconds: usize) -> Vec<String> {
        self.frames(seconds * 60);
        std::mem::take(&mut self.said)
    }

    /// The server says `lines`, each a message.
    pub fn says(&mut self, lines: &[&str]) {
        let line = |l: &&str| ChatLine {
            chat_type: 0,
            text: (*l).to_owned(),
            window: 0,
        };
        self.state.new_chat = lines.iter().map(line).collect();
        self.frames(1);
        self.state.new_chat.clear();
    }

    /// Answers each command the window sends, for `seconds`; those with no answer here.
    pub fn answer(&mut self, seconds: usize, population: &str) -> Vec<String> {
        let mut other = Vec::new();
        for _ in 0..seconds * 60 {
            self.frames(1);
            for line in std::mem::take(&mut self.said) {
                match line.as_str() {
                    "/pop" => self.says(&[population]),
                    "/myratings" => self.says(&[RATED]),
                    "/fcmd players" => self.says(&OWN),
                    "/fcmd list" => self.says(&LIST),
                    _ => other.push(line),
                }
            }
        }
        other
    }

    fn click(&mut self, r: Rect) {
        self.h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.h.press();
        self.frames(1);
        self.h.release();
        self.frames(1);
    }

    /// Clicks the Overview's control that says `label`.
    pub fn press(&mut self, label: &str) {
        self.frames(1);
        let controls = self.module.borrow().controls.clone();
        let at = controls.iter().find(|c| c.0 == label).map(|c| c.1);
        self.click(at.unwrap_or_else(|| panic!("no {label}: {controls:?}")));
    }

    fn has(&self, label: &str) -> bool {
        let module = self.module.borrow();
        module.controls.iter().any(|c| c.0 == label)
    }
}

const ONLINE: &str = "Current world population: 23";
const NOTHING: [&str; 0] = [];

#[test]
fn the_overview_asks_when_it_opens_and_for_a_new_fellowship_alone() {
    let mut s = Shown::new(Harness::with_built_in_art());
    assert_eq!(s.sent(3), NOTHING, "nothing is asked while it is closed");
    s.open(WindowId::Server);
    assert_eq!(s.sent(3), ["/pop"], "one at a time");
    s.says(&[ONLINE]);
    assert_eq!(s.sent(3), ["/myratings"]);
    s.says(&[RATED]);
    assert_eq!(s.sent(12), NOTHING, "and nothing on a timer");
    s.in_fellowship(0x5000_0002);
    assert_eq!(s.sent(3), ["/fcmd players"]);
    s.says(&OWN);
    assert_eq!(s.sent(12), NOTHING);
    assert!(!s.has("Who May Join"), "another leads it");
}

#[test]
fn an_unanswered_ask_about_the_fellowship_waits_for_refresh() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.in_fellowship(0x5000_0001);
    s.open(WindowId::Server);
    let all = s.sent(35);
    let asked = all.iter().filter(|c| *c == "/fcmd players").count();
    assert_eq!(asked, 1, "{all:?}");
}

#[test]
fn the_leader_answers_who_asks_and_says_who_may_join() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.in_fellowship(0x5000_0001);
    s.open(WindowId::Server);
    assert_eq!(s.answer(10, ONLINE), NOTHING);
    s.says(&[ASKING]);
    s.press("Accept");
    assert_eq!(s.sent(1), ["/fcmd accept Corwin Vael"]);
    assert!(!s.has("Accept"));
    s.says(&[ASKING]);
    s.press("Decline");
    assert_eq!(s.sent(1), ["/fcmd decline Corwin Vael"]);
    s.says(&[ASKING]);
    s.frames(16 * 60);
    assert!(!s.has("Accept"), "its time is over");
    // The second of the open list's rows, under the box.
    s.press("Who May Join");
    s.frames(1);
    let at = s.module.borrow().controls[0].1;
    s.click(Rect::new(at.x, at.bottom() + at.h * 1.2, at.w, at.h * 0.6));
    assert_eq!(s.sent(1), ["/fcmd allowjoin"]);
}

#[test]
fn a_fix_goes_on_a_click_and_monsters_wait_their_fifteen_seconds() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.open(WindowId::Server);
    s.answer(10, ONLINE);
    s.press("Unlock Casting");
    s.press("Clear the Hourglass");
    s.press("Show Missing Monsters");
    assert_eq!(s.sent(0), ["/fixcast", "/fixbusy", "/resendobjs"]);
    s.says(&["Please wait 4 second(s) before using this again."]);
    s.press("Show Missing Monsters in 4s");
    assert_eq!(s.sent(5), NOTHING);
    s.press("Show Missing Monsters");
    assert_eq!(s.sent(1), ["/resendobjs"]);
}

#[test]
fn the_social_window_lists_the_fellowships_and_joins_by_a_member_s_name() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.open(WindowId::Social);
    assert_eq!(s.answer(6, ONLINE), NOTHING);
    let texts = s.h.ui.windows.server_window.found.texts.clone();
    let full = "Mine Regulars | Abandoned Mine  ·  The leader answers | 10 of 10";
    assert!(texts.contains(&full.to_owned()), "{texts:?}");
    let pick = |s: &mut Shown, label: &str| {
        let controls = s.h.ui.windows.server_window.found.controls.clone();
        let at = controls.iter().find(|c| c.0 == label).expect("the control");
        s.click(at.1);
    };
    pick(&mut s, "Ashmere Expedition");
    pick(&mut s, "Join");
    assert_eq!(s.sent(1), NOTHING, "no one is named");
    s.h.ui.windows.server_window.found.player = "Marrec Dunholt".into();
    s.frames(1);
    pick(&mut s, "Join");
    assert_eq!(s.sent(1), ["/fcmd join Marrec Dunholt"]);
}
