//! The pages the servers' windows share, the bank and the leaderboards, filled by a made-up
//! server that talks as Conquest does, and the fellowship finder it fills.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use pyreal_client_contract::UiRequest;
use pyreal_horizon::art::{Art, Family};
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::pieces::Pieces;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::paint::{Painter, TextStyle};
use pyreal_horizon::ui::panels::servers::asks::{Asks, Want};
use pyreal_horizon::ui::panels::servers::bank::{self, Act, Bank, Currency, Move, Said, Takes};
use pyreal_horizon::ui::panels::servers::boards::{self, Board, Boards, Made};
use pyreal_horizon::ui::panels::servers::finder::{self, Finder, Listed};
use pyreal_horizon::ui::panels::servers::shell::{ago, ago_room, Card, Press, View};
use pyreal_horizon::ui::panels::servers::{conquest, About, Heard, Page, Server, Tab};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::quiet::ServerAsk;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

static BANK_ASK: ServerAsk = ServerAsk {
    key: "bank",
    reads: "Reading your bank",
    commands: &["/b"],
    aliases: &[("/bank balance", 0)],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, so_far| {
        let row = text.starts_with("[BANK] ") && text.contains(':');
        (row && (!so_far.is_empty() || text == "[BANK] Your balances:")).then_some(false)
    },
};

static BANK: bank::Rules = bank::Rules {
    currencies: &[
        Currency {
            name: "Pyreals",
            line: "Pyreals",
            send: Takes::Amount,
            ..Currency::PLAIN
        },
        Currency {
            name: "Luminance",
            line: "Luminance",
            withdraw: Takes::No,
            send: Takes::Amount,
            ..Currency::PLAIN
        },
        Currency {
            name: "Conquest Coins",
            line: "Conquest Coins",
            deposit: Takes::All,
            ..Currency::PLAIN
        },
        Currency {
            name: "Legendary Keys",
            line: "Legendary Keys",
            most: Some(100),
            ..Currency::PLAIN
        },
        Currency {
            name: "Trade Notes",
            deposit: Takes::All,
            sizes: &[("250,000 (MMD)", "mmd"), ("100,000 (C)", "c")],
            ..Currency::PLAIN
        },
    ],
    also: &["Daily Transfer"],
    send: "Transfer",
    everything: Some((
        "/b d",
        "Deposits the pyreals, trade notes and coins you carry.",
    )),
    wait: 5.0,
    leaves: 1,
    server_asks: false,
    note: "Luminance cannot be withdrawn. Coins stay with you.",
    command: |m| {
        let letter = ["p", "l", "c", "k", "n"][m.currency];
        let n = m.amount.map_or_else(String::new, |n| format!(" {n}"));
        let size = m.size.map_or_else(String::new, |s| format!(" {s}"));
        match m.act {
            Act::Deposit => format!("/b d {letter}{n}"),
            Act::Withdraw => format!("/b w {letter}{size}{n}"),
            Act::Send => format!("/b t {letter}{n} \"{}\"", m.to),
        }
    },
    said: |line| {
        if line.starts_with("You must wait ") {
            return Some(Said::Wait(3.0));
        }
        let moved = ["Deposited ", "Withdrew ", "Transferred ", "Received "];
        if moved.iter().any(|m| line.starts_with(m)) {
            return Some(Said::Moved);
        }
        line.starts_with("Insufficient banked")
            .then_some(Said::Refused)
    },
    reads: Some(&BANK_ASK),
};

static BOARDS: boards::Rules = boards::Rules {
    boards: &[
        Board {
            name: "Quest Bonus",
            group: "Players",
            heading: "Top 25 Players by Quest Bonus:",
            columns: &["Quest Bonus"],
            lists: "Top 25",
        },
        Board {
            name: "Level",
            group: "Players",
            heading: "Top 25 Players by Level:",
            columns: &["Level"],
            lists: "Top 25",
        },
        Board {
            name: "1v1",
            group: "Arena",
            heading: "***** Top Ten 1v1 Players *****",
            columns: &["Points", "Matches", "Wins"],
            lists: "Top 10",
        },
    ],
    ask: &BOARDS_ASK,
    heading: r"^(Top 25 Players by .+:|\*+ Top Ten .+ Players \*+)$",
    row: r"^\s*(?<rank>\d+): (?<v1>[\d,]+) - (?<name>.+?)(?<you> \(You\))?$",
    own: "",
    also: r"^\s*\.\.\.$",
    none: r"^\[TOP\] No data available",
    refused: r"^You must wait \d+ more second",
    note: "Each board can be read once a minute.",
    made: Made::new(),
};

static ARENA: boards::Rules = boards::Rules {
    boards: BOARDS.boards,
    ask: &BOARDS_ASK,
    heading: r"^\*+ Top Ten .+ Players \*+$",
    row: r"^\s*Rank #(?<rank>\d+) - (?<name>.+)\n\s*Rank Points: (?<v1>\d+)\n\s*Total Matches: (?<v2>\d+)\n\s*Total Wins: (?<v3>\d+)$",
    own: "",
    also: "",
    none: "",
    refused: "",
    note: "",
    made: Made::new(),
};

/// Boards whose answer says the player's place in a line of its own.
static PLACED: boards::Rules = boards::Rules {
    boards: BOARDS.boards,
    ask: &BOARDS_ASK,
    heading: BOARDS.heading,
    row: BOARDS.row,
    own: r"^Your place: #(?<rank>[\d,]+) - Score: (?<v1>.+?) \((?<name>.+)\)$",
    also: "",
    none: BOARDS.none,
    refused: BOARDS.refused,
    note: "",
    made: Made::new(),
};

static BOARDS_ASK: ServerAsk = ServerAsk {
    key: "boards",
    reads: "Reading a leaderboard",
    commands: &["/top qb", "/top level", "/arena rank 1v1"],
    aliases: &[],
    give_up: 8.0,
    rest: 60.0,
    answers: |text, which, so_far| BOARDS.answers(text, which, so_far),
};

static FINDER_ASK: ServerAsk = ServerAsk {
    key: "fellowships",
    reads: "Reading the fellowships",
    commands: &["/fship list"],
    aliases: &[],
    give_up: 8.0,
    rest: 3.0,
    answers: |text, _, so_far| {
        if text.starts_with("[FSHIP]: No fellowships") || text.starts_with("[FSHIP]: Please wait") {
            return Some(true);
        }
        let begins = text.starts_with("[FSHIP]: Fellowships looking");
        (begins || (!so_far.is_empty() && text.starts_with("  - "))).then_some(false)
    },
};

static FINDER: Finder = Finder {
    ask: &FINDER_ASK,
    read: |lines| {
        if lines.iter().any(|l| l.starts_with("[FSHIP]: Please wait")) {
            return None;
        }
        let row = |l: &String| {
            let (name, rest) = l.strip_prefix("  - ")?.split_once(" (Leader: ")?;
            let (leader, rest) = rest.split_once(") [")?;
            let (count, place) = rest.split_once(']')?;
            let (n, most) = count.split_once('/')?;
            Some(Listed {
                name: name.to_owned(),
                leader: leader.replace('?', ""),
                members: Some((n.parse().ok()?, most.parse().ok()?)),
                place: place.trim_start_matches(" @ ").to_owned(),
                ..Listed::default()
            })
        };
        Some(lines.iter().filter_map(row).collect())
    },
    join: |_, player| format!("/tell {player}, xp"),
    join_does: "Tells the leader xp, which asks to join.",
    by_player: true,
};

static ABOUT: About = About {
    asks: &[&BANK_ASK, &BOARDS_ASK],
    finder: Some(&FINDER),
    ..conquest::ABOUT
};

/// The sample server's module: a Bank and a Leaderboards page.
#[derive(Debug)]
struct Sample {
    bank: Rc<RefCell<Bank>>,
    boards: Rc<RefCell<Boards>>,
}

impl Server for Sample {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn tabs(&self) -> &'static [Tab] {
        &[
            Tab {
                name: "Bank",
                mark: "icon.coins",
            },
            Tab {
                name: "Leaderboards",
                mark: "menu.allegiance",
            },
        ]
    }

    fn wants(&self, page: Page) -> Vec<Want> {
        match page {
            Page::Overview | Page::Own(0) => vec![Want::new(&BANK_ASK)],
            Page::Own(_) => vec![self.boards.borrow().want()],
            Page::Server => Vec::new(),
        }
    }

    fn page(&mut self, tab: usize, v: &mut View<'_, '_, '_>, r: Rect) {
        if tab == 0 {
            self.bank.borrow_mut().draw(v, r);
        } else {
            self.boards.borrow_mut().draw(v, r);
        }
    }

    fn cards(&self, _state: &GameState, _asks: &Asks) -> Vec<Card> {
        let has = self.bank.borrow().balances[0];
        vec![Card {
            title: "Bank",
            mark: "icon.coins",
            big: has.map(|n| n.to_string()),
            rows: vec![("Legendary Keys".into(), "12".into())],
            note: Some("Everything you deposit is shared by your account.".into()),
            buttons: vec![
                ("Deposit", Press::Own(7)),
                ("Open Bank", Press::Go(Page::Own(0))),
            ],
            ..Card::default()
        }]
    }

    fn pressed(&mut self, which: u32, v: &mut View<'_, '_, '_>) {
        assert_eq!(which, 7);
        self.bank.borrow_mut().deposit_everything(v);
    }

    fn answered(&mut self, heard: Heard<'_>) -> bool {
        if *heard.ask == BANK_ASK {
            self.bank.borrow_mut().read(heard.lines)
        } else {
            self.boards.borrow_mut().answered(&heard, "Corvane Ashmere")
        }
    }

    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.bank.borrow_mut().hear(line, now, asks);
    }
}

/// The sample server's window, open in the world.
pub(crate) struct Shown {
    pub h: Harness,
    pub state: GameState,
    pub bank: Rc<RefCell<Bank>>,
    pub boards: Rc<RefCell<Boards>>,
    /// A command that went in the frames of a click, until [`Self::sent`] tells of it.
    clicked: Option<String>,
}

/// The first command the interface sends in a frame, of the window's asks or the player's.
fn command(out: &Outcome) -> Option<String> {
    let quiet = out.requests.iter().find_map(|r| match r {
        UiRequest::ChatLine { text, .. } => Some(text.clone()),
        _ => None,
    });
    quiet.or_else(|| out.chat.first().cloned())
}

impl Shown {
    pub fn new(mut h: Harness) -> Self {
        let state = GameState {
            in_world: true,
            connected: true,
            name: "Corvane Ashmere".into(),
            address: "server.example:9000".into(),
            server_id: Some(conquest::ID.into()),
            ..GameState::default()
        };
        h.frame(&state);
        let bank = Rc::new(RefCell::new(Bank::new(&BANK)));
        let boards = Rc::new(RefCell::new(Boards::new(&BOARDS)));
        h.ui.windows.server_window.fill(Box::new(Sample {
            bank: bank.clone(),
            boards: boards.clone(),
        }));
        h.ui.windows.server_window.page = Page::Server;
        h.ui.windows.open(WindowId::Server, 0.0);
        h.frame(&state);
        Self {
            h,
            state,
            bank,
            boards,
            clicked: None,
        }
    }

    /// Frames until the interface sends a command, for up to `seconds`; that command.
    pub fn sent(&mut self, seconds: u32) -> Option<String> {
        if self.clicked.is_some() {
            return self.clicked.take();
        }
        (0..seconds * 60).find_map(|_| command(&self.h.frame(&self.state)))
    }

    /// The server says `lines`, each a message, and the time its answer takes to end passes.
    pub fn says(&mut self, lines: &[&str]) {
        self.state.new_chat = lines
            .iter()
            .map(|l| ChatLine {
                chat_type: 0,
                text: (*l).to_owned(),
                window: 0,
            })
            .collect();
        self.h.frame(&self.state);
        self.state.new_chat.clear();
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.h.frame(&self.state);
        }
    }

    pub fn turn(&mut self, page: Page) {
        let now = self.h.ui.time;
        self.h.ui.windows.server_window.show(page, now);
    }

    /// Clicks the middle of `r`: what the two frames of it asked for.
    fn click(&mut self, r: Rect) -> [Outcome; 2] {
        self.h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.h.press();
        let pressed = self.h.frame(&self.state);
        self.h.release();
        let both = [pressed, self.h.frame(&self.state)];
        self.clicked = both
            .iter()
            .find_map(|o| command(o).filter(|_| o.chat.is_empty()));
        both
    }

    /// Clicks the bank's control that says `label`.
    pub fn press(&mut self, label: &str) -> Vec<String> {
        self.h.frame(&self.state);
        let at = self.control(label);
        let at = at.unwrap_or_else(|| panic!("no {label}: {:?}", self.bank.borrow().controls));
        self.click(at).into_iter().flat_map(|o| o.chat).collect()
    }

    fn control(&self, label: &str) -> Option<Rect> {
        let bank = self.bank.borrow();
        bank.controls.iter().find(|c| c.0 == label).map(|c| c.1)
    }

    /// The Social window on its Fellowship page, for a character in no fellowship.
    pub fn show_finder(&mut self) {
        self.h.ui.windows.close(WindowId::Server);
        self.h.ui.windows.open(WindowId::Social, 0.0);
    }

    /// Clicks the finder's control that says `label`; the lines that sent.
    fn pick(&mut self, label: &str) -> Vec<String> {
        self.h.frame(&self.state);
        let controls = self.h.ui.windows.server_window.found.controls.clone();
        let at = controls.iter().find(|c| c.0 == label).map(|c| c.1);
        let r = at.unwrap_or_else(|| panic!("no {label}: {controls:?}"));
        let sent = self.click(r).into_iter().flat_map(|o| o.requests);
        let said = sent.filter_map(|r| match r {
            UiRequest::ChatLineOnBehalf { text, .. } => Some(text),
            _ => None,
        });
        said.collect()
    }

    /// The Bank page open with the balances read.
    pub fn read_bank(&mut self) {
        self.turn(Page::Own(0));
        assert_eq!(self.sent(5).as_deref(), Some("/b"));
        self.says(&BALANCES);
        self.frames(120);
        assert!(self.bank.borrow().known());
    }
}

pub(crate) const BALANCES: [&str; 6] = [
    "[BANK] Your balances:",
    "[BANK] Pyreals: 1,482,350,900",
    "[BANK] Luminance: 148,220,450",
    "[BANK] Daily Transfer: 0 / 8,420,000 (+420,000 enlightenment)",
    "[BANK] Conquest Coins (non-transferable): 6,271",
    "[BANK] Legendary Keys: 412",
];

pub(crate) const QUEST_BONUS: [&str; 6] = [
    "Top 25 Players by Quest Bonus:",
    "1: 5,682 - Tamsin Vale",
    "2: 5,611 - Orrick Dunmere",
    "3: 5,340 - Sable Wynn",
    "...",
    "140: 1,240 - Corvane Ashmere (You)",
];

#[test]
fn an_amount_reads_as_players_type_one_and_nothing_else_does() {
    for (typed, want) in [
        ("500", Some(500)),
        (" 1,482,350 ", Some(1_482_350)),
        ("2.5m", Some(2_500_000)),
        ("10K", Some(10_000)),
        ("1.50b", Some(1_500_000_000)),
        ("1.2345k", None),
        ("2.5", None),
        ("0", None),
        ("-5", None),
        ("", None),
        ("k", None),
        ("5 pyreals", None),
        ("99999999999999999999", None),
    ] {
        assert_eq!(bank::amount(typed), want, "{typed:?}");
    }
    assert_eq!(
        finder::name("  Maelis   Thorne\" /quit\n"),
        "Maelis Thorne quit"
    );
    assert_eq!(finder::name("+O'Mal-ley"), "+O'Mal-ley");
}

#[test]
fn the_balances_read_line_by_line_or_from_one_message() {
    let lines = BALANCES.map(str::to_owned);
    let whole = ["Your bank (shared):\n  Pyreals: 1,482,350,900\n  Legendary Keys: ".to_owned()];
    let mut b = Bank::new(&BANK);
    assert!(!b.read(&["[BANK] Your balances:".to_owned()]) && !b.known());
    assert!(b.read(&lines));
    let want = [
        Some(1_482_350_900),
        Some(148_220_450),
        Some(6_271),
        Some(412),
        None,
    ];
    assert_eq!(b.balances, want);
    assert_eq!(b.also.len(), 1);
    assert_eq!(b.also[0].0, "Daily Transfer");
    let mut b = Bank::new(&BANK);
    assert!(b.read(&whole));
    assert_eq!(b.balances, [Some(1_482_350_900), None, None, Some(0), None]);
}

#[test]
fn the_form_holds_a_move_only_when_the_bank_would_take_it() {
    let mut b = Bank::new(&BANK);
    b.read(&BALANCES.map(str::to_owned));
    let mut form = |act, currency, amount: &str, to: &str| {
        (b.act, b.currency, b.amount, b.to) = (act, currency, amount.into(), to.into());
        b.ready().map(|m| (BANK.command)(&m))
    };
    let ok = |s: &str| Ok(s.to_owned());
    let no = |s: &str| Err(s.to_owned());
    assert_eq!(form(Act::Deposit, 0, "", ""), ok("/b d p"));
    assert_eq!(form(Act::Deposit, 0, "2.5k", ""), ok("/b d p 2500"));
    assert_eq!(form(Act::Deposit, 2, "", ""), ok("/b d c"));
    assert_eq!(form(Act::Withdraw, 0, "", ""), no(""));
    assert_eq!(
        form(Act::Withdraw, 0, "lots", ""),
        no("Enter a whole number above zero.")
    );
    assert_eq!(
        form(Act::Withdraw, 1, "5", ""),
        no(""),
        "luminance stays in"
    );
    assert_eq!(
        form(Act::Withdraw, 2, "6,272", ""),
        no("You have 6,271 in the bank.")
    );
    assert_eq!(
        form(Act::Withdraw, 3, "101", ""),
        no("You can take out 100 at a time.")
    );
    assert_eq!(form(Act::Withdraw, 4, "10", ""), ok("/b w n mmd 10"));
    assert_eq!(form(Act::Send, 0, "5", " "), no(""), "to no one");
    assert_eq!(
        form(Act::Send, 0, "5", "Maelis Thorne"),
        ok("/b t p 5 \"Maelis Thorne\"")
    );
    let all = form(Act::Send, 1, "148,220,450", "Maelis Thorne");
    assert_eq!(all, no("You can send up to 148,220,449."));
}

#[test]
fn a_send_goes_only_after_the_player_s_yes_to_the_same_move() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.read_bank();
    {
        let mut b = s.bank.borrow_mut();
        (b.act, b.amount, b.to) = (Act::Send, "500,000".into(), "Maelis Thorne".into());
    }
    assert!(s.press("Transfer").is_empty(), "the player is asked first");
    let asked = s.bank.borrow().asking.clone();
    let want = Move {
        act: Act::Send,
        currency: 0,
        size: None,
        amount: Some(500_000),
        to: "Maelis Thorne".into(),
    };
    assert_eq!(asked, Some(want));
    // Another amount is another question.
    s.bank.borrow_mut().amount = "600,000".into();
    s.frames(1);
    assert_eq!(s.bank.borrow().asking, None);
    assert!(s.press("Transfer").is_empty());
    assert!(s.press("Cancel").is_empty());
    assert_eq!(s.bank.borrow().asking, None);
    assert!(s.press("Transfer").is_empty());
    assert_eq!(
        s.press("Transfer 600,000"),
        ["/b t p 600000 \"Maelis Thorne\""]
    );
    // The next move waits the server's five seconds, and the balances are read after the change.
    s.frames(2);
    assert!(s.control("Transfer in 5s").is_some());
    s.says(&["Transferred 600,000 Pyreals to Maelis Thorne"]);
    assert_eq!(
        s.sent(6).as_deref(),
        Some("/b"),
        "read again after a change"
    );
    assert_eq!(s.sent(20), None, "and once");
    assert_eq!(s.bank.borrow().said.len(), 1);
}

#[test]
fn a_refused_move_says_so_and_counts_the_server_s_wait() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.read_bank();
    (s.bank.borrow_mut().act, s.bank.borrow_mut().amount) = (Act::Withdraw, "10".into());
    let wait = "You must wait 3 more second(s) before using this bank command again.";
    s.says(&[wait]);
    s.frames(1);
    assert_eq!(s.bank.borrow().refused.as_deref(), Some(wait));
    assert!(s.press("Withdraw in 3s").is_empty(), "it waits");
    s.frames(200);
    assert_eq!(s.press("Withdraw"), ["/b w p 10"]);
    assert_eq!(s.bank.borrow().refused, None);
    assert_eq!(s.sent(10), None, "nothing changed, so nothing is asked");
}

#[test]
fn a_move_typed_by_hand_starts_the_wait_and_never_shortens_one() {
    let mut b = Bank::new(&BANK);
    b.moved_by_hand(100.0);
    assert!((b.wait(101.0) - 4.0).abs() < 1e-9);
    let mut asks = Asks::default();
    b.hear("You must wait 9 more second(s)", 102.0, &mut asks);
    let told = b.wait(102.0);
    b.moved_by_hand(90.0);
    assert!((b.wait(102.0) - told).abs() < 1e-9);
}

#[test]
fn the_session_s_times_and_words_stand_apart_and_long_words_are_cut() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.read_bank();
    let long = "Received 500,000 Pyreals from Maelis Thorne of the Far Reaches (offline)";
    s.says(&["Deposited 412,000 luminance", long]);
    let now = s.h.ui.time;
    for (said, age) in s.bank.borrow_mut().said.iter_mut().zip([35.0, 3_540.0]) {
        said.0 = now - age;
    }
    s.h.frame(&s.state);
    let words = s.control(long).expect("the long line");
    let art = Art::new(Arc::new(Pieces::built_in()));
    let mut p = Painter {
        list: &mut DrawList::default(),
        art: &art,
        scale: 1.0,
        screen: (1920.0, 1080.0),
        fade: 1.0,
    };
    let small = TextStyle::new(Family::Body, 11.0, 0xFFFF_FFFF);
    let room = ago_room(&mut p, &small);
    let ages = (0..60).chain((60..3_600).step_by(60));
    for age in ages.chain((3_600..3_600_000).step_by(3_600)) {
        let says = ago(f64::from(age));
        assert!(p.measure(&small, &says) <= room, "{says}");
    }
    // Cut to its room, the line is whole in its hover.
    s.h.move_to(words.x + words.w / 2.0, words.y + words.h / 2.0);
    s.frames(120);
    let tip = s.h.ui.windows.tip().map(|t| t.0.clone());
    assert_eq!(tip.as_deref(), Some(long));
}

#[test]
fn a_card_s_buttons_turn_the_page_and_reach_the_server_s_module() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.read_bank();
    assert_eq!(s.press("Deposit Everything"), ["/b d"]);
    s.frames(1);
    assert!(s.control("Deposit in 5s").is_some());
}

#[test]
fn a_chosen_currency_comes_from_the_open_list() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.read_bank();
    s.bank.borrow_mut().act = Act::Send;
    assert!(s.press("Currency").is_empty());
    let at = s.control("Currency").expect("the box");
    // The second of the list's rows, under the box: only what can be sent is on it.
    let row = Rect::new(at.x, at.bottom() + at.h * 1.2, at.w, at.h * 0.6);
    s.click(row);
    assert_eq!(BANK.currencies[s.bank.borrow().currency].name, "Luminance");
}

#[test]
fn a_board_reads_its_rows_and_the_player_s_own_under_them() {
    let lines = QUEST_BONUS.map(str::to_owned);
    let t = boards::read(&BOARDS, &lines, "Corvane Ashmere").expect("a board");
    assert_eq!(t.rows.len(), 3);
    assert_eq!(
        (t.rows[1].rank, t.rows[1].name.as_str()),
        (2, "Orrick Dunmere")
    );
    assert_eq!(t.rows[0].values, ["5,682"]);
    let own = t.own.expect("the player's own");
    assert_eq!(
        (own.rank, own.name.as_str(), own.you),
        (140, "Corvane Ashmere", true)
    );
    // On the list, the player's row stays on it.
    let t = boards::read(&BOARDS, &lines[..4], "Sable Wynn").expect("a board");
    assert!(t.own.is_none() && t.rows[2].you);
    let none = ["[TOP] No data available for this leaderboard yet.".to_owned()];
    assert_eq!(
        boards::read(&BOARDS, &none, ""),
        Some(boards::Table::default())
    );
    let wait = ["You must wait 40 more second(s) before using /top qb again.".to_owned()];
    assert_eq!(boards::read(&BOARDS, &wait, ""), None);
}

#[test]
fn a_board_in_one_message_with_many_columns_reads_whole() {
    let text = "***** Top Ten 1v1 Players *****\n  Rank #1 - Sable Wynn\n  Rank Points: 61\n  \
                Total Matches: 31\n  Total Wins: 24\n  Rank #2 - Jorund Pike\n  Rank Points: 54\n  \
                Total Matches: 32\n  Total Wins: 20";
    assert_eq!(ARENA.answers(text, 2, &[]), Some(true));
    let t = boards::read(&ARENA, &[text.to_owned()], "Jorund Pike").expect("a board");
    assert_eq!(t.rows[0].values, ["61", "31", "24"]);
    assert_eq!((t.rows[1].rank, t.rows[1].you), (2, true));
}

#[test]
fn only_the_board_asked_for_and_its_own_lines_are_taken() {
    let so_far = ["Top 25 Players by Quest Bonus:".to_owned()];
    assert_eq!(BOARDS.answers(QUEST_BONUS[0], 0, &[]), Some(false));
    assert_eq!(
        BOARDS.answers(QUEST_BONUS[0], 1, &[]),
        None,
        "another board"
    );
    assert_eq!(
        BOARDS.answers(QUEST_BONUS[1], 0, &[]),
        None,
        "no heading yet"
    );
    assert_eq!(BOARDS.answers(QUEST_BONUS[1], 0, &so_far), Some(false));
    assert_eq!(BOARDS.answers("...", 0, &so_far), Some(false));
    assert_eq!(
        BOARDS.answers("Tamsin Vale tells you hello", 0, &so_far),
        None
    );
}

#[test]
fn the_player_s_place_is_taken_before_the_board_too() {
    let place = "Your place: #1,204 - Score: 12 (Corvane Ashmere)";
    let empty = "[TOP] No data available for this leaderboard yet.";
    let so_far = [place.to_owned()];
    assert_eq!(PLACED.answers(place, 0, &[]), Some(false));
    assert_eq!(PLACED.answers(empty, 0, &so_far), Some(true));
    let t = boards::read(&PLACED, &[place, empty].map(str::to_owned), "").expect("a board");
    assert!(t.rows.is_empty());
    assert_eq!(t.own.map(|o| (o.rank, o.you)), Some((1204, true)));

    // Before a board with rows, the heading still has to be this board's, and come first.
    assert_eq!(PLACED.answers(QUEST_BONUS[0], 0, &so_far), Some(false));
    assert_eq!(PLACED.answers(QUEST_BONUS[0], 1, &so_far), None);
    assert_eq!(PLACED.answers(QUEST_BONUS[1], 0, &so_far), None);
    let lines = [place, QUEST_BONUS[0], QUEST_BONUS[1]].map(str::to_owned);
    assert_eq!(PLACED.answers(QUEST_BONUS[1], 0, &lines[..2]), Some(false));
    let t = boards::read(&PLACED, &lines, "").expect("a board");
    assert_eq!((t.rows.len(), t.own.map(|o| o.rank)), (1, Some(1204)));

    // The place alone is no board.
    assert_eq!(boards::read(&PLACED, &so_far, ""), None);
}

#[test]
fn choosing_a_board_reads_it_and_a_resting_one_keeps_its_rows() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.turn(Page::Own(1));
    assert_eq!(s.sent(5).as_deref(), Some("/top qb"));
    s.says(&QUEST_BONUS);
    s.frames(240);
    assert_eq!(s.boards.borrow().standing(0).map(|r| r.rank), Some(140));
    let row = |s: &Shown, i: usize| s.boards.borrow().rows_drawn[i].1;
    let level = row(&s, 1);
    s.click(level);
    assert_eq!(s.boards.borrow().board, 1);
    assert_eq!(s.sent(5).as_deref(), Some("/top level"));
    s.says(&["[TOP] No data available for this leaderboard yet."]);
    s.frames(240);
    assert_eq!(s.boards.borrow().table(1), Some(&boards::Table::default()));
    let first = row(&s, 0);
    s.click(first);
    assert_eq!(
        s.sent(10),
        None,
        "the first was asked for under a minute ago"
    );
    assert!(s.boards.borrow().table(0).is_some());
}

pub(crate) const FELLOWSHIPS: [&str; 5] = [
    "[FSHIP]: Fellowships looking for members (tell any member 'xp' to join):",
    "  - Night Shift (Leader: Tamsin Vale) [11/14] @ Tou-Tou v2",
    "  - Bobo Runs (Leader: Brannoc Teague) [14/14] @ Abandoned Mines",
    "  - Lum Farm, All Welcome (Leader: Isaura Fen) [13/14] @ Freebooter Keep Black Market v3",
    "  - Casual (Leader: ?) [4/14]",
];

/// The Social window's Fellowship page finds the server's fellowships and joins by its own words.
#[test]
fn the_finder_lists_the_server_s_fellowships_and_joins_on_a_click() {
    let mut s = Shown::new(Harness::with_built_in_art());
    s.show_finder();
    assert_eq!(s.sent(5).as_deref(), Some("/fship list"), "as it comes up");
    s.says(&FELLOWSHIPS);
    s.frames(200);
    let found = |s: &Shown| s.h.ui.windows.server_window.found.texts.clone();
    assert_eq!(
        found(&s)[0],
        "Fellowships",
        "a full or closed one is listed too"
    );
    assert!(found(&s)
        .contains(&"Night Shift | Led by Tamsin Vale  ·  Tou-Tou v2 | 11 of 14".to_owned()));
    assert!(!found(&s).iter().any(|t| t.contains("refused")));
    let joins = |s: &mut Shown, name: &str| {
        s.pick(name);
        s.pick("Join")
    };
    assert_eq!(joins(&mut s, "Night Shift"), ["/tell Tamsin Vale, xp"]);
    assert!(joins(&mut s, "Bobo Runs").is_empty(), "it is full");
    assert!(joins(&mut s, "Casual").is_empty(), "no one is named");
    s.h.ui.windows.server_window.found.player = "Ansel Rook".into();
    assert_eq!(s.pick("Join"), ["/tell Ansel Rook, xp"]);
    // Nothing goes again by itself, and Refresh reads the list again.
    assert_eq!(s.sent(10), None);
    s.pick("Refresh");
    assert_eq!(s.sent(5).as_deref(), Some("/fship list"));
    s.says(&["[FSHIP]: No fellowships are currently looking for members."]);
    s.frames(200);
    assert!(found(&s).contains(&"No fellowship can be joined right now.".to_owned()));
    s.pick("Refresh");
    s.sent(5);
    s.says(&["[FSHIP]: Please wait 4 seconds before using this command again."]);
    s.frames(200);
    let refused =
        "The server refused: [FSHIP]: Please wait 4 seconds before using this command again.";
    assert!(found(&s).contains(&refused.to_owned()), "{:?}", found(&s));
}
