//! Hollowtide's pages, filled from recorded lines of the server's own.

use std::cell::RefCell;
use std::rc::Rc;

use pyreal_client_contract::journal::QuestTimerView;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState, Item};
use pyreal_horizon::ui::panels::servers::asks::{Asks, Want};
use pyreal_horizon::ui::panels::servers::hollowtide::{self, Hollowtide};
use pyreal_horizon::ui::panels::servers::shell::{Card, View};
use pyreal_horizon::ui::panels::servers::{About, Heard, Page, Server, Tab};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::server_hooks::{click, menu, said, ME};
use crate::server_shots::{drawn, folder, window};
use crate::ui_shots::write_part;
use crate::Harness;

/// The module, held where a test can look into it.
#[derive(Debug)]
struct Held(Rc<RefCell<Hollowtide>>);

impl Server for Held {
    fn about(&self) -> &'static About {
        self.0.borrow().about()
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
    fn pressed(&mut self, which: u32, v: &mut View<'_, '_, '_>) {
        self.0.borrow_mut().pressed(which, v);
    }
    fn answered(&mut self, heard: Heard<'_>) -> bool {
        self.0.borrow_mut().answered(heard)
    }
    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().hear(line, now, asks);
    }
    fn typed(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().typed(line, now, asks);
    }
    fn item_acts(&self, state: &GameState, item: &Item) -> Vec<(u32, &'static str)> {
        self.0.borrow().item_acts(state, item)
    }
    fn item_act(&mut self, which: u32, item: &Item, now: f64, asks: &mut Asks) -> Option<String> {
        self.0.borrow_mut().item_act(which, item, now, asks)
    }
    fn chat_links(&self, text: &str) -> Vec<(usize, usize, String)> {
        self.0.borrow().chat_links(text)
    }
    fn paste(&mut self) -> Option<String> {
        self.0.borrow_mut().paste()
    }
    fn follow(&mut self, state: &GameState, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().follow(state, now, asks);
    }
}

/// What the Journal reads the quests with, once at sign-in.
const QUEST_LOG: &str = "@questlog";

const BOSSES: Page = Page::Own(0);
const GROUPS: Page = Page::Own(1);
const LOCKS: Page = Page::Own(2);
const PK: Page = Page::Own(3);

const RISINGS: &[&str] = &[
    "Bael'Zharon is abroad now! He withdraws in 18 minutes. He rises somewhere in the Direlands; finding the way is up to you.",
    "Next risings: Sat 20:00, Sun 20:00, Mon 20:00 (server time, UTC-5).",
    "Your first victory over Bael'Zharon this week earns a bonus reward.",
    "Old Bitterfrost rises Friday at 20:00 server time (UTC-5), in 2 h 48 min, and stays 60 minutes. He rises somewhere in the frozen north; finding the way is up to you.",
    "After that: Sun 09:00 (server time, UTC-5).",
    "You have had this week's first victory bonus from Old Bitterfrost.",
    "Festival bosses rise only in their season: Jack o' the Harvest during Festival Season.",
    "2 reward(s) wait for room in your pack: @worldboss claim.",
];
const LIVE: &[&str] = &[
    "Live event now: Tusker Raid, near 42.3N, 33.6E (levels 8 to 15). About 24 minutes remain.",
    "The next live event follows in about 40 minutes.",
];
const FROSTFELL: &[&str] = &[
    "Frostfell is running (through 01-01).",
    "  Snow falls on the towns.",
];
const POSTS: &[&str] = &[
    "--- Looking for group: 3 ---",
    "Borin the Bold (fellowship of 3, level 80, 42.1N, 33.6E, 5 min ago): Olthoi (north): need a healer",
    "Corvane Ashmere (level 126, 12 min ago): Tusker tunnels, any level",
    "Sho-Li (level 20, 8.0S, 0.4W, 41 min ago): Learning the ropes",
];
const LOCKED: &[&str] = &["--- 3 locked ---", "Atlan Sword", "Diadem", "Pearl Ring"];
const ALL_ON: &[&str] = &[
    "@pkladder shows the renown ladder.",
    "@bounty lists the bounties.",
    "@shrines shows who holds the Shadow Shrines.",
];
const ALL_OFF: &[&str] = &["The player-killer board is not open on this world."];
const RENOWN: &[&str] = &[
    "--- Season 1: the renown ladder ---",
    "1. Borin the Bold: 1420 renown, 1,031 kills, streak 6 (Wanted)",
    "2. Mira: 90 renown, 1 kill, streak 0",
    "You: rank 14, 40 renown, 3 kills, 1 death, streak 1 (best 2), infamy 4.",
];
const HEADS: &[&str] = &[
    "--- Bounties ---",
    "Borin the Bold (level 126): 1,250,000 pyreals from 3 posters",
    "Mira (level 60): 9,000 pyreals from 1 poster",
    "You are owed 4,500 pyreals. @bounty collect to take it.",
];
const HELD: &[&str] = &[
    "--- The Shadow Shrines ---",
    "Shadow Shrine of the Empyrean Ruin (the Empyrean ruin, 81.4N 32.9W): unclaimed",
    "Shadow Shrine of Zombie Castle (Zombie Castle, 45.2S 39.1E): held by Borin's allegiance for 11 more hours; Mira is attuning it (contested)",
    "Your allegiance holds 1: 7.5% more experience from creatures.",
];

/// Hollowtide's window, open in the world on its Server page, which asks nothing.
struct Shown {
    h: Harness,
    state: GameState,
    it: Rc<RefCell<Hollowtide>>,
}

fn item(id: u32, name: &str) -> Item {
    Item {
        id: ObjectId(id),
        name: name.to_owned(),
        ..Item::default()
    }
}

impl Shown {
    fn new(mut h: Harness) -> Self {
        let state = GameState {
            in_world: true,
            connected: true,
            name: "Corvane Ashmere".into(),
            level: 126,
            address: "hollowtide.example:9000".into(),
            // Friday 2026-12-25, 22:12 UTC, to a player in New York.
            wall: 1_798_236_720,
            utc_offset: -5 * 3600,
            server_id: Some(hollowtide::ID.into()),
            player_id: Some(ME),
            pack: vec![
                item(0x8000_0001, "Gold Diadem"),
                item(0x8000_0002, "Pearl Ring"),
            ],
            side_packs: vec![(
                item(0x8000_0009, "Sack"),
                vec![item(0x8000_0003, "Pearl Ring")],
            )],
            equipped: vec![Item {
                worn: 1,
                ..item(0x8000_0004, "Atlan Sword")
            }],
            ..GameState::default()
        };
        h.frame(&state);
        let it = Rc::new(RefCell::new(Hollowtide::default()));
        let held = Box::new(Held(it.clone()));
        h.ui.windows.server_window.fill(held);
        h.ui.windows.server_window.page = Page::Server;
        h.ui.windows.open(WindowId::Server, 0.0);
        h.frame(&state);
        Self { h, state, it }
    }

    fn frame(&mut self) -> Outcome {
        self.h.frame(&self.state)
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// The commands of the window's own asks in `seconds`, and when each went.
    fn asked(&mut self, seconds: u32) -> Vec<(f64, String)> {
        let mut all = Vec::new();
        for _ in 0..seconds * 60 {
            let out = self.frame();
            let now = self.h.ui.time;
            all.extend(out.requests.into_iter().filter_map(|r| match r {
                UiRequest::ChatLine { text, .. } => Some((now, text)),
                _ => None,
            }));
        }
        all
    }

    fn says(&mut self, lines: &[&str]) {
        self.state.new_chat = lines
            .iter()
            .map(|l| ChatLine {
                chat_type: 0,
                text: (*l).to_owned(),
                window: 0,
            })
            .collect();
        self.frame();
        self.state.new_chat.clear();
    }

    fn turn(&mut self, page: Page) {
        let now = self.h.ui.time;
        self.h.ui.windows.server_window.show(page, now);
    }

    /// Turns to `page` and answers each of its asks with what `with` has for it.
    fn read(&mut self, page: Page, with: &[(&str, &[&str])]) {
        self.turn(page);
        let mut left: Vec<&str> = with.iter().map(|(c, _)| *c).collect();
        for _ in 0..with.len() * 60 * 12 {
            if left.is_empty() {
                break;
            }
            let out = self.frame();
            for r in out.requests {
                let UiRequest::ChatLine { text, .. } = r else {
                    continue;
                };
                if text == QUEST_LOG {
                    continue;
                }
                let at = with.iter().find(|(c, _)| *c == text);
                let (command, lines) = at.unwrap_or_else(|| panic!("asked {text}"));
                left.retain(|c| c != command);
                self.says(lines);
            }
        }
        assert!(left.is_empty(), "never asked: {left:?}");
        // The answers without a last line of their own end by silence.
        self.frames(180);
    }

    fn labels(&self) -> Vec<String> {
        let it = self.it.borrow();
        it.controls.iter().map(|c| c.0.clone()).collect()
    }

    /// Clicks the `nth` control that says `label`; what the frames of it asked for.
    fn press(&mut self, label: &str, nth: usize) -> Vec<Outcome> {
        self.frame();
        let at = {
            let it = self.it.borrow();
            let mut all = it.controls.iter().filter(|c| c.0 == label);
            all.nth(nth).map(|c| c.1)
        };
        let r = at.unwrap_or_else(|| panic!("no {label}: {:?}", self.labels()));
        self.h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.h.press();
        let pressed = self.frame();
        self.h.release();
        vec![pressed, self.frame()]
    }

    fn sends(&mut self, label: &str, nth: usize) -> Vec<String> {
        let out = self.press(label, nth).into_iter();
        out.flat_map(|o| o.chat).collect()
    }

    fn overview(&mut self, pk: &[&str]) {
        let with = [("/worldboss", RISINGS), ("/events", LIVE), ("/pkboard", pk)];
        self.read(Page::Overview, &with);
    }

    fn tabs(&self) -> Vec<&'static str> {
        self.h.ui.windows.server_window.tabs_drawn.clone()
    }
}

/// The window's own asks among what `outs` asked for.
fn asks_in(outs: Vec<Outcome>) -> impl Iterator<Item = String> {
    let all = outs.into_iter().flat_map(|o| o.requests);
    all.filter_map(|r| match r {
        UiRequest::ChatLine { text, .. } => Some(text),
        _ => None,
    })
}

fn shown() -> Shown {
    Shown::new(Harness::with_built_in_art())
}

#[test]
fn the_overview_asks_three_things_once_and_well_under_the_server_s_pace() {
    let mut s = shown();
    s.turn(Page::Overview);
    let mut went = s.asked(40);
    let log = went.iter().filter(|(_, l)| l == QUEST_LOG).count();
    assert!(log <= 1 && went.len() <= 4, "{went:?}");
    went.retain(|(_, l)| l != QUEST_LOG);
    let lines: Vec<&str> = went.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(lines, ["/worldboss", "/events", "/pkboard"]);
    for two in went.windows(2) {
        assert!(two[1].0 - two[0].0 >= 4.0, "{went:?}");
    }
}

#[test]
fn turning_every_page_over_and_over_never_passes_three_lines_in_ten_seconds() {
    let mut s = shown();
    let mut went = Vec::new();
    for _ in 0..4 {
        for page in [Page::Overview, BOSSES, GROUPS, LOCKS] {
            s.turn(page);
            went.extend(s.asked(3));
        }
    }
    for (i, (at, _)) in went.iter().enumerate() {
        let within = went[i..].iter().filter(|(t, _)| t - at < 10.0);
        assert!(within.count() <= 3, "{went:?}");
    }
    for (i, (at, line)) in went.iter().enumerate() {
        let again = went[i + 1..].iter().find(|(_, l)| l == line);
        assert!(again.is_none_or(|(t, _)| t - at >= 30.0), "{went:?}");
    }
}

#[test]
fn the_bosses_page_claims_and_sets_a_waypoint_to_the_event() {
    let mut s = shown();
    let with = [
        ("/worldboss", RISINGS),
        ("/events", LIVE),
        ("/festival", FROSTFELL),
    ];
    s.read(BOSSES, &with);
    {
        let it = s.it.borrow();
        let (bosses, _) = it.bosses.as_ref().expect("the bosses");
        assert_eq!((bosses.bosses.len(), bosses.rewards), (2, 2));
        assert!(it.events.is_some() && it.festivals.is_some());
    }
    s.press("Set Waypoint", 0);
    let to = s.h.ui.windows.waypoints.active.as_ref();
    assert_eq!(to.map(|w| (w.ns, w.ew)), Some((42.3, 33.6)));
    assert_eq!(s.sends("Claim", 0), ["/worldboss claim"]);
}

#[test]
fn a_schedule_switched_off_leaves_nothing_to_claim() {
    let mut s = shown();
    let with: [(&str, &[&str]); 3] = [
        (
            "/worldboss",
            &["World bosses are not on a schedule right now."],
        ),
        ("/events", &["No live events are scheduled."]),
        ("/festival", &["No festival is running."]),
    ];
    s.read(BOSSES, &with);
    assert!(s.labels().is_empty(), "{:?}", s.labels());
}

#[test]
fn a_post_goes_up_and_down_by_click_and_a_tell_starts_on_the_chat_bar() {
    let mut s = shown();
    s.read(GROUPS, &[("/lfgboard", POSTS)]);
    assert_eq!(s.sends("Take Down", 0), ["/lfgboard clear"]);
    s.says(&["Your post is down."]);
    s.frame();
    assert!(!s.labels().contains(&"Take Down".to_owned()));
    assert!(s.sends("Post", 0).is_empty(), "nothing written");
    s.it.borrow_mut().groups.draft = "Olthoi hive\nneed  two".into();
    assert_eq!(s.sends("Post", 0), ["/lfgboard post Olthoi hive need two"]);
    s.says(&["Posted to the looking-for-group board."]);
    s.frame();
    assert!(s.labels().contains(&"Take Down".to_owned()));
    let mut out = s.press("Send Tell", 1);
    out.push(s.frame());
    let mut asked = out.iter().flat_map(|o| &o.requests).rev();
    let draft = asked.find_map(|r| match r {
        UiRequest::ChatEntry { text, .. } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(draft, Some("@tell Sho-Li, "));
}

#[test]
fn a_locked_item_unlocks_by_its_number_and_one_of_two_is_chosen_first() {
    let mut s = shown();
    s.read(LOCKS, &[("/lockeditems", LOCKED)]);
    assert_eq!(s.labels(), ["Unlock", "Unlock", "Choose"]);
    assert_eq!(s.sends("Unlock", 1), ["/unlockitem 0x80000001"]);
    s.says(&["Diadem is unlocked."]);
    s.frame();
    assert_eq!(s.labels(), ["Unlock", "Choose"]);
    assert!(s.sends("Choose", 0).is_empty());
    s.frame();
    assert_eq!(s.labels(), ["Unlock", "Close", "Unlock", "Unlock"]);
    assert_eq!(s.sends("Unlock", 2), ["/unlockitem 0x80000003"]);
    s.says(&["Pearl Ring is unlocked."]);
    s.frame();
    assert_eq!(s.labels(), ["Unlock"]);
}

#[test]
fn the_pk_tab_is_there_only_while_the_server_has_some_of_it_on() {
    let mut s = shown();
    s.overview(ALL_OFF);
    let own = ["Overview", "Bosses", "Groups", "Locked Items", "Server"];
    assert_eq!(s.tabs(), own);
    let mut s = shown();
    s.overview(ALL_ON);
    let own = [
        "Overview",
        "Bosses",
        "Groups",
        "Locked Items",
        "PK",
        "Server",
    ];
    assert_eq!(s.tabs(), own);
    let mut s = shown();
    s.overview(&["@bounty lists the bounties."]);
    s.read(
        PK,
        &[(
            "/bounty",
            &["No bounties stand. @bounty post <name> <pyreals> to post one."],
        )],
    );
    assert_eq!(s.labels(), ["Bounties", "Post Bounty", "Withdraw Bounty"]);
}

#[test]
fn a_bounty_is_put_to_the_player_before_a_line_goes() {
    let mut s = shown();
    s.overview(&["@bounty lists the bounties."]);
    s.read(PK, &[("/bounty", HEADS)]);
    assert_eq!(s.sends("Collect", 0), ["/bounty collect"]);
    assert!(s.sends("Post Bounty", 0).is_empty(), "nothing written");
    {
        let pk = &mut s.it.borrow_mut().pk;
        (pk.on, pk.pyreals) = ("Varrick Thole".into(), "100,000".into());
    }
    assert!(s.sends("Post Bounty", 0).is_empty(), "it asks first");
    assert!(s.sends("Cancel", 0).is_empty());
    assert!(s.sends("Post Bounty", 0).is_empty());
    // An amount changed after the question is a new question.
    s.it.borrow_mut().pk.pyreals = "200,000".into();
    s.frames(2);
    assert!(!s.labels().contains(&"Post 100,000 Pyreals".to_owned()));
    assert!(s.sends("Post Bounty", 0).is_empty());
    let line = s.sends("Post 200,000 Pyreals", 0);
    assert_eq!(line, ["/bounty post Varrick Thole 200000"]);
    assert!(s.sends("Withdraw Bounty", 0).is_empty());
    assert_eq!(s.sends("Withdraw It", 0), ["/bounty cancel Varrick Thole"]);
}

#[test]
fn an_item_s_menu_locks_it_then_unlocks_it_and_links_it_in_the_chat() {
    let mut s = shown();
    s.read(LOCKS, &[("/lockeditems", &["You have no locked items."])]);
    s.h.ui.windows.close(WindowId::Server);
    // The Gold Diadem, first in the pack: Lock and Link in Chat are its menu's last rows.
    let rows = menu(&mut s.h, &s.state);
    let outs = click(&mut s.h, &s.state, rows[rows.len() - 2]);
    assert_eq!(said(&outs), ["/lockitem 0x80000001"]);
    s.says(&["Diadem is locked: it can't be dropped, given away, salvaged, sold or drained. @unlockitem to undo."]);
    let rows = menu(&mut s.h, &s.state);
    let outs = click(&mut s.h, &s.state, rows[rows.len() - 2]);
    assert_eq!(said(&outs), ["/unlockitem 0x80000001"]);
    s.says(&["Diadem is unlocked."]);
    let rows = menu(&mut s.h, &s.state);
    let outs = click(&mut s.h, &s.state, *rows.last().expect("rows"));
    assert!(said(&outs).is_empty(), "the window's own question");
    let mut asked: Vec<String> = asks_in(outs).collect();
    asked.extend(s.asked(6).into_iter().map(|(_, l)| l));
    assert_eq!(asked, ["/itemlink make 0x80000001"]);
    s.says(&["ITEMLINK 1234567 Diadem"]);
    let mut drafts = Vec::new();
    for _ in 0..180 {
        drafts.extend(s.frame().requests.into_iter().filter_map(|r| match r {
            UiRequest::ChatEntry { text, .. } => Some(text),
            _ => None,
        }));
    }
    assert_eq!(drafts, ["[Diadem #1234567]"]);
}

#[test]
fn a_linked_item_in_the_chat_is_asked_for_by_its_number_on_a_click() {
    let mut s = shown();
    s.says(&["Mira says, \"look: [Atlan Sword #7654321]\""]);
    s.frame();
    let at = s.h.ui.hud.log.control("Say: /itemlink show 7654321");
    let outs = click(&mut s.h, &s.state, at.expect("the link"));
    assert_eq!(said(&outs), ["/itemlink show 7654321"]);
}

/// Each of Hollowtide's pages, into `hollowtide-<page>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_hollowtide_s_pages_for_a_person_to_look_at() {
    let Some(dir) = folder() else {
        return;
    };
    let (h, art) = drawn();
    let mut s = Shown::new(h);
    let shot = |s: &mut Shown, name: &str| {
        s.h.move_to(2.0, 2.0);
        s.frames(3);
        let r = window(&s.h, WindowId::Server);
        write_part(
            &dir.join(format!("hollowtide-{name}.png")),
            &s.h,
            &art,
            Some(r),
        );
    };
    s.turn(Page::Overview);
    s.frames(30);
    shot(&mut s, "overview-reading");
    let mut s = Shown::new(drawn().0);
    s.state.journal.quests_known = true;
    s.state.journal.quests = [("Aerlinthe Recall", 0.0), ("Facility Hub", 5_400.0)]
        .map(|(title, left)| QuestTimerView {
            title: title.to_owned(),
            min_delta: 72_000,
            ready_at: Some(s.state.clock + left),
            ..QuestTimerView::default()
        })
        .into();
    s.overview(ALL_ON);
    let festival: [(&str, &[&str]); 1] = [("/festival", FROSTFELL)];
    s.read(BOSSES, &festival);
    shot(&mut s, "bosses");
    s.read(GROUPS, &[("/lfgboard", POSTS)]);
    shot(&mut s, "groups");
    s.read(LOCKS, &[("/lockeditems", LOCKED)]);
    s.press("Choose", 0);
    shot(&mut s, "locked-items");
    s.read(PK, &[("/pkladder", RENOWN)]);
    shot(&mut s, "pk-renown");
    s.press("Bounties", 0);
    s.read(PK, &[("/bounty", HEADS)]);
    shot(&mut s, "pk-bounties");
    {
        let pk = &mut s.it.borrow_mut().pk;
        (pk.on, pk.pyreals) = ("Varrick Thole".into(), "100,000".into());
    }
    s.press("Post Bounty", 0);
    shot(&mut s, "pk-bounty-asked");
    s.press("Shrines", 0);
    s.read(PK, &[("/shrines", HELD)]);
    shot(&mut s, "pk-shrines");
    s.turn(Page::Overview);
    s.frames(20);
    shot(&mut s, "overview");
    s.turn(Page::Server);
    s.frames(20);
    shot(&mut s, "server");
    s.h.ui.windows.close(WindowId::Server);
    let rows = menu(&mut s.h, &s.state);
    let (first, last) = (rows[0], rows[rows.len() - 1]);
    let round = Rect::new(
        first.x - 60.0,
        first.y - 60.0,
        first.w + 120.0,
        last.bottom() - first.y + 90.0,
    );
    write_part(
        &dir.join("hollowtide-item-menu.png"),
        &s.h,
        &art,
        Some(round),
    );
}
