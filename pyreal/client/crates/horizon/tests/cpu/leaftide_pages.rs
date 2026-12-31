//! Infinite Leaftide's window filled from lines and properties in its server's own forms: what
//! each page asks, shows and sends, the Social window's fellowships and the health of nearby
//! creatures.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use pyreal_client_contract::view::FellowshipView;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::servers::asks::{Asks, Want};
use pyreal_horizon::ui::panels::servers::leaftide::{self, Leaftide};
use pyreal_horizon::ui::panels::servers::shell::{Card, View};
use pyreal_horizon::ui::panels::servers::{About, Heard, Page, Server, Tab};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

/// The server's module, kept in reach of the test.
#[derive(Debug, Clone)]
struct Kept(Rc<RefCell<Leaftide>>);

impl Server for Kept {
    fn about(&self) -> &'static About {
        &leaftide::ABOUT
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
    fn answered(&mut self, heard: Heard<'_>) -> bool {
        self.0.borrow_mut().answered(heard)
    }
    fn hear(&mut self, line: &str, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().hear(line, now, asks);
    }
    fn follow(&mut self, state: &GameState, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().follow(state, now, asks);
    }
    fn fellowship_row_h(&self, name: Option<&str>) -> f32 {
        self.0.borrow().fellowship_row_h(name)
    }
    fn fellowship_row(&mut self, v: &mut View<'_, '_, '_>, r: Rect) {
        self.0.borrow_mut().fellowship_row(v, r);
    }
    fn runs_fellowship(&self, name: &str) -> bool {
        self.0.borrow().runs_fellowship(name)
    }
    fn nearby_health(&mut self, on: bool, now: f64, asks: &mut Asks) {
        self.0.borrow_mut().nearby_health(on, now, asks);
    }
}

/// The answers, in the forms of the server's source at 5e0fe27c.
const ANSWERS: [(&str, &[&str]); 9] = [
    (
        "/bonus",
        &[
            "[BONUS] Your XP multiplier from Quests is: x3.41",
            "[BONUS] Your XP multiplier from Equipment is: x1.12",
            "[BONUS] Your XP multiplier from Enlightenment is: x1.94",
            "[BONUS] Your Total XP multiplier is: x7.41",
        ],
    ),
    (
        "/bonuses",
        &[
            "Lum Week: Kill luminance (T11+) x2, Shiny spawn chance x3 - ends in 2d 5h.",
            "Event: the Hunt: Bounty kills x1.5 - ends in 12m.",
            "Bonuses stack up to x4 in total.",
            "Community goal Rebuild the Bridge: 12,500 / 50,000 - bring Oak Planks to the Mason.",
        ],
    ),
    ("/qb", &["Your current quest bonus count: 1,204"]),
    (
        "/qb list",
        &[
            "Your completed quest bonus list:",
            "AerlintheRecall",
            "AsheronsCastle",
            "ColosseumMaster",
            "GaerlanKilled",
            "Your incomplete quest bonus list:",
            "BlackMarrowKey",
            "BurunLiberator",
            "FrozenValleyStart",
            "HoshinoFortress",
            "NiftisOfTheNorth",
            "VirindiConsul",
        ],
    ),
    (
        "/aug",
        &[
            "---------------------------",
            "Advanced Augmentation Levels:",
            "Creature: 6,312",
            "Item: 4,298",
            "Life: 4,305",
            "War: 4,011",
            "Void: 12",
            "Melee: 0",
            "Missile: 4,500",
            "Duration: 5",
            "Specialization: 2",
            "Summon: 1",
            "Hunting rewards this week:",
            "  Kills this week: 12,400",
            "Augmentation gems in your pack: Creature 3, War 1. /usegems uses them all.",
        ],
    ),
    (
        "/b",
        &[
            "[BANK] Your balances are:",
            "[BANK] Pyreals: 1,204,551,000",
            "[BANK] Luminance: 88,412,900,000",
            "[BANK] Saved Experience: 5,000,000 (refills your unassigned experience automatically as you spend)",
            "[BANK] Legendary Keys: 41",
            "[BANK] Mythical Keys: 2",
            "[BANK] Enlightened Coins: 312",
            "[BANK] Weakly Enlightened Coins: 9",
            "[BANK] Prestige Coins: 77 (bound to you - deposit / withdraw only)",
            "[BANK] Enlightenment Tokens: 3 (bound to you - deposit / withdraw only)",
        ],
    ),
    (
        "/top qb",
        &[
            "Top 25 Players by Quest Bonus:",
            "1: 2,204 - Tamsin Vale",
            "2: 2,187 - Orrick Dunmere",
            "3: 1,990 - Sable Wynn",
            "(Showing accounts active in the last 30 days.)",
            "Your placement (live): #148 - Score: 1,204 (Corvane Ashmere)",
        ],
    ),
    (
        "/fship list",
        &[
            "[FSHIP]: Fellowships in your area:",
            "  'Lantern Company' led by Tamsin Vale",
            "  'Far Hunters' led by Orrick Dunmere (FULL)",
            "  'Night Shift' led by Sable Wynn (Leader not in area)",
            "  'Valley of Death' led by the server",
            "---------------------------",
        ],
    ),
    (
        "/autofellow",
        &["Auto fellowship is ON. Use /autofellow on or /autofellow off."],
    ),
];

const LEDGER: &str = "v3|1,2,3,4;\
    1|15|1|812.5|2000||300123|3|100667|0|100668|Sweep of the Fifteenth|Bag of Rebirth|Use this, then wait.|T15|T15 lands or higher;\
    2|0|2|412|500|Tusker|0|1|0|0|0|Tusker Hunt|Mystery reward|A mystery: revealed when the bounty is done.|VoD|Valley of Death;\
    3|0|2|1000|1000|Olthoi|300124|5|100667|0|100668|Olthoi Hunt|Enlightened Coin|Bank it, or trade it.|Olthoi Island|Olthoi Island;\
    4|empty";

/// What the server pushes of the character.
fn pushed() -> BTreeMap<u32, i64> {
    let week_end = 1_798_160_400 + 3 * 86_400 + 7 * 3_600;
    [
        (9004, 1_204_551_000),
        (9005, 88_412_900_000),
        (9015, 41),
        (9020, 312),
        (50601, 77),
        (9007, 6_312),
        (9008, 4_298),
        (9009, 4_305),
        (9010, 12),
        (9011, 4_011),
        (9022, 0),
        (9023, 4_500),
        (50667, 15),
        (50671, 12_400),
        (50672, week_end),
        (50673, 33_600),
        (50674, 67_200),
        (50675, 134),
        (50676, 269),
        (50686, 90),
        (50687, 90),
        (50692, 180),
        (50678, 2),
        (50679, 6_500),
        (50680, 4_500),
        (50681, 4_500),
        (50682, 4_000),
        (50688, 6_000),
        (50689, 3_900),
    ]
    .into()
}

/// Infinite Leaftide's window, open in the world.
pub(crate) struct Shown {
    pub h: Harness,
    pub state: GameState,
    pub server: Rc<RefCell<Leaftide>>,
}

/// The quiet asks and the player's own commands of a frame.
fn commands(out: &Outcome) -> Vec<String> {
    let asks = out.requests.iter().filter_map(|r| match r {
        UiRequest::ChatLine { text, .. } | UiRequest::ChatLineOnBehalf { text, .. } => {
            Some(text.clone())
        }
        _ => None,
    });
    asks.chain(out.chat.iter().cloned()).collect()
}

impl Shown {
    pub fn new(mut h: Harness) -> Self {
        let mut state = GameState {
            in_world: true,
            connected: true,
            name: "Corvane Ashmere".into(),
            level: 1_284,
            xp_this: Some(1_640_178_229),
            xp_next: Some(3_905_186_307),
            address: "server.example:9000".into(),
            wall: 1_798_160_400,
            server_id: Some(leaftide::ID.into()),
            ..GameState::default()
        };
        state.own_properties.ints.extend([(390, 47), (9043, 15)]);
        state.own_properties.int64s = pushed();
        state.own_properties.strings.insert(57702, LEDGER.into());
        h.frame(&state);
        let server = Rc::new(RefCell::new(Leaftide::default()));
        let window = &mut h.ui.windows.server_window;
        window.fill(Box::new(Kept(server.clone())));
        window.page = Page::Server;
        h.ui.windows.open(WindowId::Server, 0.0);
        h.frame(&state);
        Self { h, state, server }
    }

    /// The server says `lines`, a message each.
    pub fn says(&mut self, lines: &[&str]) -> Vec<String> {
        self.state.new_chat = lines
            .iter()
            .map(|l| ChatLine {
                chat_type: 0,
                text: (*l).to_owned(),
                window: 0,
            })
            .collect();
        let out = self.h.frame(&self.state);
        self.state.new_chat.clear();
        commands(&out)
    }

    /// Runs `seconds`, the server answering each command it has an answer for; what was sent.
    pub fn run(&mut self, seconds: usize) -> Vec<String> {
        let mut sent: Vec<String> = Vec::new();
        let mut answered = 0;
        for _ in 0..seconds * 60 {
            sent.extend(commands(&self.h.frame(&self.state)));
            while let Some(text) = sent.get(answered).cloned() {
                answered += 1;
                if let Some((_, lines)) = ANSWERS.iter().find(|(c, _)| *c == text) {
                    sent.extend(self.says(lines));
                }
            }
        }
        sent
    }

    /// What is sent over ten minutes, five seconds at a time.
    fn later(&mut self) -> Vec<String> {
        let mut sent = Vec::new();
        for _ in 0..120 {
            self.h.ui.time += 5.0;
            sent.extend(commands(&self.h.frame(&self.state)));
        }
        sent
    }

    pub fn turn(&mut self, page: Page) {
        let now = self.h.ui.time;
        self.h.ui.windows.server_window.show(page, now);
    }

    /// Clicks the middle of `r`; what that sent.
    pub fn click(&mut self, r: Rect) -> Vec<String> {
        self.h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.h.frame(&self.state);
        self.h.press();
        let mut sent = commands(&self.h.frame(&self.state));
        self.h.release();
        sent.extend(commands(&self.h.frame(&self.state)));
        sent
    }

    /// Clicks a bounty's button.
    pub fn bounty(&mut self, label: &str, key: u32) -> Vec<String> {
        self.h.frame(&self.state);
        let controls = self.server.borrow().bounties.controls.clone();
        let at = controls.iter().find(|c| (c.0, c.1) == (label, key));
        let r = at.unwrap_or_else(|| panic!("no {label} {key}: {controls:?}"));
        self.click(r.2)
    }

    /// The Social window on its Fellowship page.
    pub fn social(&mut self) {
        self.h.ui.windows.close(WindowId::Server);
        self.h.ui.windows.open(WindowId::Social, 0.0);
    }

    /// The character is in the fellowship called `name`, or in none.
    pub fn in_fellowship(&mut self, name: Option<&str>) {
        self.state.fellowship_view = name.map(|name| FellowshipView {
            name: name.into(),
            open_fellow: true,
            ..FellowshipView::default()
        });
    }
}

fn shown() -> Shown {
    Shown::new(Harness::with_built_in_art())
}

#[test]
fn each_page_asks_for_what_the_server_does_not_push_and_asks_once() {
    let mut s = shown();
    for (page, asks) in [
        (Page::Overview, &["/bonus", "/bonuses"][..]),
        (Page::Own(leaftide::BOUNTIES), &[]),
        (Page::Own(leaftide::AUGMENTATIONS), &["/aug"]),
        (Page::Own(leaftide::BANK), &["/b"]),
        (Page::Own(leaftide::LEADERBOARDS), &["/top qb"]),
        (Page::Server, &[]),
    ] {
        s.turn(page);
        assert_eq!(s.run(6), asks, "{page:?}");
        assert!(s.later().is_empty(), "{page:?}: nothing on a timer");
    }
    let mut s = shown();
    s.turn(Page::Own(leaftide::BONUSES));
    assert_eq!(s.run(8), ["/bonus", "/bonuses", "/qb"]);
}

#[test]
fn the_overview_s_cards_say_what_was_read_and_pushed() {
    let mut s = shown();
    s.turn(Page::Overview);
    s.run(15);
    let cards = |s: &Shown| {
        let asks = &s.h.ui.windows.server_window.asks;
        s.server.borrow().cards(&s.state, asks)
    };
    let c = cards(&s);
    let row = |i: usize, n: usize| {
        let (name, value) = &c[i].rows[n];
        format!("{name}: {value}")
    };
    assert_eq!(c[0].big.as_deref(), Some("1,284"));
    assert_eq!(row(0, 0), "To level 1,285: 2,265,008,078");
    assert_eq!(
        (row(0, 1), row(0, 2)),
        ("Tier: 15".into(), "Enlightenments: 47".into())
    );
    assert_eq!(row(1, 0), "Sweep of the Fifteenth: 812.5 of 2,000");
    assert_eq!(c[1].note.as_deref(), Some("3 going, 1 slot free"));
    assert_eq!(row(2, 1), "Luminance: 88,412,900,000");
    assert_eq!(c[3].big.as_deref(), Some("Tier 15"));
    assert_eq!(row(3, 0), "Life: 4,305 of 4,500");
    assert_eq!(c[4].big.as_deref(), Some("x7.41"));
    assert_eq!(row(5, 2), "Rebuild the Bridge: 12,500 of 50,000");
    // Off to a login with nothing pushed or read, each card says so.
    let bare = shown();
    let mut state = bare.state.clone();
    state.own_properties = Default::default();
    let c = Leaftide::default().cards(&state, &Asks::default());
    assert_eq!(c[2].rows[0].1, "Not read yet");
    assert_eq!(c[4].note.as_deref(), Some("Not read yet"));
}

#[test]
fn a_bounty_is_given_up_with_two_clicks_and_kept_with_the_other() {
    let mut s = shown();
    s.turn(Page::Own(leaftide::BOUNTIES));
    s.run(1);
    let forfeits = "Abandoning your bounty #2 forfeits it and its reward: Tusker Hunt -> Mystery reward (412/500 in VoD). To abandon it, type /bounty abandon 2 again within 30 seconds. To keep it, do nothing.";
    assert_eq!(s.bounty("Abandon", 2), ["/bounty abandon 2"]);
    s.says(&[forfeits]);
    assert!(s.bounty("Keep", 2).is_empty());
    assert!(s.bounty("Abandon", 2).is_empty(), "the server still waits");
    assert_eq!(s.bounty("Forfeit It", 2), ["/bounty abandon 2"]);
    s.says(&["Bounty #2 abandoned: Tusker Hunt"]);
    s.h.frame(&s.state);
    let controls = &s.server.borrow().bounties.controls;
    assert!(controls.iter().all(|c| c.0 == "Abandon"));
}

#[test]
fn a_bank_move_shows_in_the_balances_the_server_pushes() {
    let mut s = shown();
    s.turn(Page::Own(leaftide::BANK));
    assert_eq!(s.run(5), ["/b"]);
    assert_eq!(s.server.borrow().bank.balances[3], Some(2), "read");
    assert_eq!(s.server.borrow().bank.also[0].1, "5,000,000");
    s.state.own_properties.int64s.insert(9015, 40);
    s.says(&["Withdrew 1 Legendary Keys"]);
    assert_eq!(s.server.borrow().bank.balances[2], Some(40));
    assert!(s.run(30).is_empty(), "nothing is read again");
}

#[test]
fn the_social_window_lists_the_fellowships_nearby_and_asks_a_leader_to_join() {
    let mut s = shown();
    s.social();
    let sent = s.run(8);
    assert!(sent.contains(&"/fship list".to_owned()), "{sent:?}");
    assert!(sent.contains(&"/autofellow".to_owned()), "{sent:?}");
    assert_eq!(sent.len(), 2, "each once");
    let list = s.h.ui.windows.server_window.found.controls.clone();
    let row = |name: &str| list.iter().find(|c| c.0 == name).map(|c| c.1);
    assert!(row("Valley of Death").is_none(), "{list:?}");
    let r = row("Lantern Company").unwrap_or_else(|| panic!("{list:?}"));
    assert!(s.click(r).is_empty());
    let join = row("Join").expect("Join");
    assert_eq!(s.click(join), ["/t Tamsin Vale, xp"]);
}

#[test]
fn the_area_switch_sends_what_was_picked_and_waits_as_the_server_does() {
    let mut s = shown();
    s.social();
    s.run(8);
    let at = |s: &Shown| s.server.borrow().fellowships.switch.expect("the switch");
    let r = at(&s);
    assert_eq!(s.click(r), ["/autofellow off"]);
    s.says(&["Auto fellowship is OFF: you stay out of area fellowships and keep your own."]);
    let r = at(&s);
    assert!(s.click(r).is_empty(), "off a moment ago");
    s.run(12);
    let r = at(&s);
    assert_eq!(s.click(r), ["/autofellow on"]);
}

#[test]
fn an_area_s_own_fellowship_can_only_be_quit() {
    let mut s = shown();
    s.social();
    s.in_fellowship(Some("Valley of Death"));
    s.run(8);
    let window = |s: &Shown| {
        let w = &s.h.ui.windows.server_window;
        (
            w.runs_fellowship("Valley of Death"),
            w.fellowship_row_h(Some("Valley of Death")),
        )
    };
    let (runs, h) = window(&s);
    assert!(!runs);
    s.says(&["You joined the Valley of Death fellowship with everyone here. Type /autofellow off to leave it."]);
    let (runs, taller) = window(&s);
    assert!(runs && taller > h);
    s.says(&["You left the Valley of Death fellowship."]);
    assert!(!window(&s).0);
}

#[test]
fn nearby_health_is_asked_for_only_when_the_player_turns_it_on() {
    use pyreal_horizon::ui::awareness::HealthBars;
    let mut s = shown();
    assert!(s.run(5).is_empty());
    s.h.ui.options.awareness.nearby_health = true;
    assert_eq!(s.run(5), ["/nearbyhealth on"]);
    s.h.ui.options.awareness.health_bars = HealthBars::Off;
    assert_eq!(s.run(5), ["/nearbyhealth off"]);
}
