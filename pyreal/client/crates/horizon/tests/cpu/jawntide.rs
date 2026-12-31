//! JawnTide's window filled from its own replies: what its pages ask for, what their buttons
//! send, and an instrument that draws each page.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::servers::asks::{Asks, Want};
use pyreal_horizon::ui::panels::servers::bank::Act;
use pyreal_horizon::ui::panels::servers::jawntide::arena::Kind;
use pyreal_horizon::ui::panels::servers::jawntide::{self, JawnTide, ARENA, BANK, MULE, TOWNS};
use pyreal_horizon::ui::panels::servers::shell::{Card, View};
use pyreal_horizon::ui::panels::servers::{About, Heard, Page, Server, Tab};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::HorizonUi;

use crate::ui_shots::write_part;
use crate::Harness;

const BALANCES: &str = "Your bank (shared by every character on your account):\n  Pyreals: 4,812,500\n  PK Trophies: 318\n  Luminance: 12,400,000\n  Darkbeat's Lost Storage Key: 0\n  Hera's Vault Key: 2\n  Shimmering Skeleton Key: 0";
const LOG: &str = "Your last 7 bank entries (newest first, UTC):\n  12-25 00:12 Ansel Reed: withdraw -250,000 Pyreals (balance 4,812,500)\n  12-24 23:30 Ansel Reed: receive from Ondrick +25 PK Trophies (balance 318)\n  12-24 22:58 Ansel Reed: deposit +1,204,300 Pyreals (balance 5,062,500)\n  12-24 22:57 Ansel Reed: sale +86,000 Pyreals (balance 3,858,200)\n  12-23 19:02 Wren Reed: send to Brannoc -10 PK Trophies (balance 293)\n  12-23 18:40 Wren Reed: withdraw -1 Hera's Vault Key (balance 2)\n  12-22 04:15 Wren Reed: deposit +400,000 Luminance (balance 12,400,000)";
const RICHEST: &str = "Top banks: Pyreals\n   1. Corvane: 2,418,000,000\n   2. Marrow Vane: 1,960,250,000\n   3. Pell Asher: 1,102,400,000\n   4. Iveth Stone: 845,000,000\n   5. Hale Merrin: 790,115,000\n   6. Quillon: 512,000,000\n   7. Ansel Reed: 4,812,500";
const SALES: &str = "Vendor sales go into your bank. /bank sales coins pays you in coins again.";
const PURCHASES: &str = "When your pack is short at a vendor, the rest is paid from your bank without asking (the default). /bank purchases ask for a popup, /bank purchases off: never.";
const INFO: &str = "*********\nCurrent Arena Queues\n  1v1: 1 players queued with longest wait at 0h 1m 4s\n  One Ten (110): 0 players queued with longest wait at 0h 0m 0s\n  2v2: 0 players queued, with longest wait at 0h 0m 0s\n  FFA: 2 players queued, with longest wait at 0h 4m 10s\n  Tugak: 0 players queued, with longest wait at 0h 0m 0s\n  Group:\n\nActive Arena Matches:\n  1v1: \n    EventID: 812\n    Arena: Desert March\n    Players:\n    Brannoc vs. Sel of Arwic\n    Time Remaining: 0h 6m 12s\n\n  2v2: No active events\n  FFA: \n    EventID: 813\n    Arena: Pyramid\n    Players:\n    Tessaly Crow vs. Ondrick vs. Hale Merrin vs. Quillon\n    Time Remaining: 0h 11m 40s\n\n  Tugak: No active events\n  Group: No active events\n\n*********";
const LADDER: [(&str, i64, i64, i64); 10] = [
    ("Marrow Vane", 1_988, 171, 30),
    ("Tessaly Crow", 1_914, 150, 44),
    ("Brannoc", 1_877, 139, 51),
    ("Hale Merrin", 1_820, 98, 40),
    ("Ondrick", 1_801, 121, 66),
    ("Sel of Arwic", 1_774, 77, 31),
    ("Quillon", 1_752, 88, 52),
    ("Iveth Stone", 1_731, 64, 29),
    ("Ansel Reed", 1_718, 59, 33),
    ("Pell Asher", 1_706, 71, 48),
];
const OWNERS: &str = "Town Owners:\nHoltburg is owned by Marrow Vane\nShoushi is owned by Marrow Vane\nYaraq is owned by nobody";
const GUESTS: &str = "Can use your mule while it's summoned (2/20): Brannoc, Wren Asher";
const MULE_OPEN: [&str; 2] = [
    "This mule is using 4100 of 5100 storage slots.",
    "The mule window lists 600 items at a time: showing 1-600 of 4100 (page 1 of 7). Buy a page entry to turn the page.",
];

fn record() -> String {
    let mut out = "********* Arena Stats for Ansel Reed *********\n\n".to_owned();
    for (name, rank, fought, wins, losses) in [
        ("1v1", "  Rank: 14\n  Rank Points: 1,642\n", 50, 31, 19),
        ("One Ten (110)", "  Rank: 0\n  Rank Points: 0\n", 0, 0, 0),
        ("2v2", "  Rank: 22\n  Rank Points: 1,508\n", 9, 4, 5),
        ("FFA", "  Rank: 9\n  Rank Points: 1,590\n", 17, 6, 11),
        ("Tugak", "  Rank: 0\n  Rank Points: 0\n", 0, 0, 0),
        ("Group", "", 3, 2, 1),
    ] {
        out += &format!("{name}\n{rank}  Matches: {fought}\n  Wins: {wins}\n  Draws: 0\n  Losses: {losses}\n  Disqualified: 0\n  Kills: 1\n  Deaths: 1\n  Damage Dealt: 1\n  Damage Received: 1\n\n");
    }
    out + "Totals:\n  Total Matches: 79\n\n*****************************"
}

fn ladder(name: &str) -> String {
    let mut out = format!("***** Top Ten {name} Players *****\n\n");
    for (i, (who, points, wins, losses)) in LADDER.iter().enumerate() {
        out += &format!("  Rank #{} - {who}\n  Rank Points: {points}\n  Total Matches: {}\n  Total Wins: {wins}\n  Total Draws: 0\n  Total Losses: {losses}\n\n", i + 1, wins + losses);
    }
    out + "**********"
}

/// What the server answers each command with.
fn reply(command: &str) -> Option<String> {
    Some(match command {
        "/bank" => BALANCES.into(),
        "/bank log 20" => LOG.into(),
        "/bank sales" => SALES.into(),
        "/bank purchases" => PURCHASES.into(),
        "/top bank pyreals" => RICHEST.into(),
        "/top bank trophies" => "Top banks: PK Trophies\n  (nobody yet)".into(),
        "/arena info" => INFO.into(),
        "/arena stats" => record(),
        "/town-owners" => OWNERS.into(),
        "/town-control-respite Holtburg" => {
            "Your clan can attack Holtburg again in 93.41666666666667 minutes".into()
        }
        "/town-control-respite Shoushi" => {
            "Your clan is not currently limited by a respite and can attack Shoushi any time".into()
        }
        "/mule storage list" => GUESTS.into(),
        _ => ladder(command.strip_prefix("/arena rank ")?),
    })
}

/// The window's own module, kept where a test can look at it.
#[derive(Debug)]
struct Kept(Rc<RefCell<JawnTide>>);

impl Server for Kept {
    fn about(&self) -> &'static About {
        &jawntide::ABOUT
    }
    fn tabs(&self) -> &'static [Tab] {
        self.0.borrow().tabs()
    }
    fn wants(&self, page: Page) -> Vec<Want> {
        self.0.borrow().wants(page)
    }
    fn page(&mut self, tab: usize, v: &mut View<'_, '_, '_>, r: Rect) {
        self.0.borrow_mut().page(tab, v, r);
    }
    fn cards(&self, state: &GameState, asks: &Asks) -> Vec<Card> {
        self.0.borrow().cards(state, asks)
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

struct Shown {
    h: Harness,
    state: GameState,
    j: Rc<RefCell<JawnTide>>,
    /// The commands sent, and the frame each went in.
    sent: Vec<(usize, String)>,
    frame: usize,
    /// Whether the server answers what is asked quietly.
    answers: bool,
}

impl Shown {
    fn new(h: Harness) -> Self {
        let mut s = Self {
            h,
            state: GameState {
                in_world: true,
                connected: true,
                name: "Ansel Reed".into(),
                level: 180,
                address: "server.example:9000".into(),
                server_id: Some(jawntide::ID.into()),
                wall: 1_798_160_400,
                clock: 10_000.0,
                ..GameState::default()
            },
            j: Rc::default(),
            sent: Vec::new(),
            frame: 0,
            answers: true,
        };
        s.h.frame(&s.state);
        let module = Box::new(Kept(Rc::clone(&s.j)));
        s.h.ui.windows.server_window.fill(module);
        s.h.ui.windows.server_window.page = Page::Server;
        s.h.ui.windows.open(WindowId::Server, 0.0);
        s.frames(1);
        s
    }

    /// `n` frames, the server answering each command in the frame after it.
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let out = self.h.frame(&self.state);
            self.state.new_chat.clear();
            self.frame += 1;
            let quiet = out.requests.iter().filter_map(|r| match r {
                UiRequest::ChatLine { text, .. } => Some(text.clone()),
                _ => None,
            });
            for text in quiet.chain(out.chat.iter().cloned()) {
                if let Some(said) = reply(&text).filter(|_| self.answers) {
                    self.state.new_chat.push(line(&said));
                }
                self.sent.push((self.frame, text));
            }
        }
    }

    fn seconds(&mut self, n: usize) {
        self.frames(n * 60);
    }

    fn says(&mut self, text: &str) {
        self.state.new_chat.push(line(text));
        self.frames(1);
    }

    fn turn(&mut self, page: Page) {
        let now = self.h.ui.time;
        self.h.ui.windows.server_window.show(page, now);
    }

    /// The commands sent since the last call.
    fn commands(&mut self) -> Vec<String> {
        std::mem::take(&mut self.sent)
            .into_iter()
            .map(|(_, text)| text)
            .collect()
    }

    /// Clicks the page's control `n` of those that say `label`.
    fn press(&mut self, label: &str, n: usize) {
        self.frames(1);
        let controls = self.j.borrow().controls().to_vec();
        let at = controls.iter().filter(|c| c.0 == label).nth(n);
        let r = at.unwrap_or_else(|| panic!("no {label}: {controls:?}")).1;
        self.click(r.x + r.w / 2.0, r.y + r.h / 2.0);
    }

    fn click(&mut self, x: f32, y: f32) {
        self.h.move_to(x, y);
        self.h.press();
        self.frames(1);
        self.h.release();
        self.frames(1);
    }

    fn labels(&mut self) -> Vec<String> {
        self.frames(1);
        let j = self.j.borrow();
        j.controls().iter().map(|c| c.0.clone()).collect()
    }
}

fn line(text: &str) -> ChatLine {
    ChatLine {
        chat_type: 0,
        text: text.to_owned(),
        window: 0,
    }
}

fn shown() -> Shown {
    Shown::new(Harness::with_built_in_art())
}

#[test]
fn the_arena_page_fills_as_answers_come_a_shared_wait_apart() {
    let mut s = shown();
    s.turn(Page::Own(ARENA));
    s.seconds(12);
    let gaps: Vec<_> = s.sent.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().all(|g| *g >= 3 * 60), "{:?}", s.sent);
    assert_eq!(
        s.commands(),
        ["/arena info", "/arena stats", "/arena rank 1v1"]
    );
    s.seconds(60);
    assert!(s.commands().is_empty(), "nothing goes on a timer");
    let j = s.j.borrow();
    assert_eq!(j.arena.info.as_ref().map(|i| i.matches.len()), Some(2));
    assert!(j.arena.record.is_some());
    assert_eq!(j.ladders.standing(0).map(|r| r.rank), Some(9));
}

#[test]
fn a_join_pressed_while_the_page_fills_goes_before_the_page_s_own_asks() {
    let mut s = shown();
    s.turn(Page::Own(ARENA));
    s.seconds(1);
    assert_eq!(s.commands(), ["/arena info"]);
    s.press("Join", 1);
    assert!(s.commands().is_empty(), "the server would refuse it yet");
    assert!(s.labels().iter().any(|l| l.starts_with("Join in ")));
    s.seconds(4);
    assert_eq!(s.commands(), ["/arena join 110"]);
    s.says("You have successfully joined the 1v1 arena queue");
    assert_eq!(s.j.borrow().arena.queued, Some(Kind::OneTen));
    s.seconds(15);
    let after = s.commands();
    assert_eq!(after.len(), 3, "{after:?}");
    assert!(after.contains(&"/arena info".to_owned()), "read again");
    s.press("Leave", 0);
    s.seconds(4);
    assert_eq!(s.commands(), ["/arena cancel"]);
}

#[test]
fn a_join_taken_back_or_left_behind_never_goes() {
    let mut s = shown();
    s.turn(Page::Own(ARENA));
    s.seconds(1);
    s.press("Join", 0);
    let counting = s.labels()[0].clone();
    s.press(&counting, 0);
    s.seconds(10);
    assert!(!s.commands().iter().any(|c| c.contains("join")));
}

#[test]
fn a_town_is_checked_only_when_its_button_is_pressed() {
    let mut s = shown();
    s.turn(Page::Own(TOWNS));
    s.seconds(10);
    assert_eq!(s.commands(), ["/town-owners"]);
    s.press("Check", 0);
    s.seconds(4);
    assert_eq!(s.commands(), ["/town-control-respite Holtburg"]);
}

#[test]
fn the_bank_page_reads_its_parts_and_a_change_reads_the_log_alone() {
    let mut s = shown();
    s.turn(Page::Own(BANK));
    s.seconds(20);
    assert_eq!(
        s.commands(),
        [
            "/bank",
            "/bank log 20",
            "/top bank pyreals",
            "/bank sales",
            "/bank purchases"
        ]
    );
    s.says("Deposited 500 Pyreals. Bank balance: 4,813,000.");
    s.seconds(10);
    assert_eq!(s.commands(), ["/bank log 20"]);
    assert_eq!(s.j.borrow().bank.form.balances[0], Some(4_813_000));
    s.press("Put What I Sell For in the Bank", 0);
    // The switches were read, so opening the page again asks for the rest alone.
    s.turn(Page::Server);
    s.seconds(5);
    s.commands();
    s.says("Ondrick sent 25 PK Trophies to your bank. Bank balance: 343.");
    s.seconds(10);
    assert!(s.commands().is_empty(), "no page shows the bank");
    assert_eq!(s.j.borrow().news.len(), 1);
}

#[test]
fn the_mule_is_searched_only_while_it_is_open_and_its_gem_only_on_a_click() {
    let mut s = shown();
    s.turn(Page::Own(MULE));
    s.seconds(6);
    assert_eq!(s.commands(), ["/mule storage list"]);
    assert!(!s.labels().contains(&"Search".to_owned()));
    s.press("Get a My Mule Gem", 0);
    assert_eq!(s.commands(), ["/mule"]);
    for l in MULE_OPEN {
        s.says(l);
    }
    s.j.borrow_mut().search.words = "taper".into();
    s.press("Search", 0);
    assert_eq!(s.commands(), ["/mule search taper"]);
    s.press("Next", 0);
    assert_eq!(s.commands(), ["/mule page 2"]);
    s.press("Remove", 1);
    assert_eq!(s.commands(), ["/mule storage remove Wren Asher"]);
    s.says("Your mule stays behind.");
    assert!(!s.labels().contains(&"Search".to_owned()));
}

#[test]
fn a_filter_is_chosen_from_its_open_list() {
    let mut s = shown();
    s.turn(Page::Own(MULE));
    s.seconds(6);
    s.says(MULE_OPEN[0]);
    s.commands();
    s.press("Type", 0);
    let controls = s.j.borrow().controls().to_vec();
    let at = controls.iter().find(|c| c.0 == "Type").expect("the box").1;
    // The second of the list's rows, under the box: the first is Any.
    s.click(at.x + at.w / 2.0, at.bottom() + at.h * 1.5);
    s.frames(1);
    assert_eq!(s.j.borrow().search.kind, Some(0));
    assert!(s.commands().is_empty(), "a choice sends nothing");
}

/// Each page as its answers fill it, into `jawntide-<page>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_every_jawntide_page_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).expect("the pictures' folder");
    pyreal_client_contract::options::store::init();
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let mut s = Shown::new(Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    });
    let shot = |s: &mut Shown, name: &str| {
        s.h.move_to(5.0, 5.0);
        s.frames(2);
        let rects = s.h.ui.windows.rects(1.0);
        let at = rects.iter().find(|(w, _)| *w == WindowId::Server);
        let r = at.expect("the window").1;
        write_part(
            &dir.join(format!("jawntide-{name}.png")),
            &s.h,
            &art,
            Some(r),
        );
    };
    s.seconds(1);
    shot(&mut s, "server");
    s.turn(Page::Own(ARENA));
    s.seconds(1);
    s.press("Join", 1);
    shot(&mut s, "arena-filling");
    s.press("Join", 0);
    s.seconds(4);
    s.says("You cannot join an arena queue while you are PK tagged");
    s.seconds(8);
    shot(&mut s, "arena-refused");
    s.press("Join", 0);
    s.seconds(4);
    s.says("You have successfully joined the 1v1 arena queue");
    s.seconds(8);
    shot(&mut s, "arena-queued");
    s.turn(Page::Own(TOWNS));
    s.seconds(5);
    shot(&mut s, "towns-quiet");
    s.press("Check", 0);
    s.press("Check", 1);
    s.seconds(9);
    for l in [
        "Ondrick sent 25 PK Trophies to your bank. Bank balance: 318.",
        "Quillon has slain Governor of Yaraq throwing Yaraq into conflict.  With no current owner, clan Tessaly Crow is poised to claim ownership of Yaraq.  Who will try to stop them?",
        "The battle for ownership of Holtburg has ended.  Clan Marrow Vane has slain the Governor of Holtburg.  Sel of Arwic has failed to defend Holtburg from the attack of clan Marrow Vane and the attackers have prevailed in taking ownership of Holtburg!",
        "The battle for ownership of Yaraq has ended.  Clan Tessaly Crow has failed to kill Governor of Yaraq before the conflict period expired and have failed in their attack!  Ownership of Yaraq is still unclaimed.",
        "A new player has queued for a 1v1 arena match. There is currently 1 player queued for 1v1",
    ] {
        s.says(l);
        s.seconds(1);
    }
    s.press("Check", 0);
    s.press("Check", 1);
    s.seconds(9);
    shot(&mut s, "towns");
    s.turn(Page::Own(BANK));
    s.seconds(1);
    shot(&mut s, "bank-filling");
    s.seconds(20);
    shot(&mut s, "bank");
    {
        let form = &mut s.j.borrow_mut().bank.form;
        (form.act, form.currency) = (Act::Withdraw, 7);
        form.amount = "5".into();
    }
    s.says("Your bank doesn't have 1,250,000 Pyreals. Use /bank to see your balance.");
    shot(&mut s, "bank-refused");
    s.turn(Page::Own(MULE));
    s.seconds(5);
    shot(&mut s, "mule-closed");
    for l in MULE_OPEN {
        s.says(l);
    }
    shot(&mut s, "mule-open");
    {
        let search = &mut s.j.borrow_mut().search;
        (search.kind, search.skill, search.weapon) = (Some(4), Some(0), Some(0));
        search.spells[0].text = "legendary".into();
        search.numbers[0].typed = "420".into();
    }
    s.press("Add Another Spell", 0);
    s.press("Add Another Number", 0);
    s.press("Search", 0);
    s.says("Mule search found 12 matching items.");
    shot(&mut s, "mule-searched");
    s.press("Slot", 0);
    shot(&mut s, "mule-list");
    s.click(5.0, 5.0);
    s.turn(Page::Overview);
    s.seconds(12);
    shot(&mut s, "overview");
}
