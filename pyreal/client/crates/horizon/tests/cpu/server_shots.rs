//! Not a claim: instruments that draw the server windows with the interface's own art into PNG
//! files under `PYREAL_UI_SHOTS`, for a person to look at.

use std::path::PathBuf;
use std::sync::Arc;

use pyreal_horizon::art::Art;
use pyreal_horizon::draw::{DrawList, Rect};
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::input::InputFrame;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::HorizonUi;

use crate::ui_shots::write_part;
use crate::Harness;

/// The pictures' folder, made; `None` with no `PYREAL_UI_SHOTS`.
pub(crate) fn folder() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("PYREAL_UI_SHOTS")?);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    pyreal_client_contract::options::store::init();
    Some(dir)
}

/// A character in the world on the known server `id`.
fn on(id: &str) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Corvane Ashmere".into(),
        level: 284,
        xp_this: Some(1_640_178_229),
        xp_next: Some(3_905_186_307),
        address: format!("{id}.example:9000"),
        wall: 1_798_160_400,
        clock: 10_000.0,
        server_id: Some(id.into()),
        ..GameState::default()
    }
}

/// The interface with its own art, and that art.
pub(crate) fn drawn() -> (Harness, Arc<Art>) {
    let art = Arc::new(Art::new(Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    let h = Harness {
        ui: HorizonUi::new(Arc::clone(&art), Default::default()),
        list: DrawList::default(),
        input: InputFrame::default(),
        screen: (1920.0, 1080.0),
    };
    (h, art)
}

/// The world says `lines` this frame, a message each.
fn say(h: &mut Harness, state: &mut GameState, lines: &[&str]) {
    state.new_chat = lines
        .iter()
        .map(|text| ChatLine {
            chat_type: 0,
            text: (*text).to_owned(),
            window: 0,
        })
        .collect();
    h.frame(state);
    state.new_chat.clear();
}

/// Where window `id` stands.
pub(crate) fn window(h: &Harness, id: WindowId) -> Rect {
    let rects = h.ui.windows.rects(1.0);
    let at = rects.iter().find(|(w, _)| *w == id);
    at.expect("the window").1
}

/// Each page of the DreamWeave window with made-up readings, into `dreamweave-<page>.png`: run it
/// on two builds to compare them.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_every_dreamweave_page_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::dreamweave::native::PAGES;
    let Some(dir) = folder() else {
        return;
    };
    let (mut h, art) = drawn();
    let mut state = on("dreamweave");
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    let lines = [
        "[BANK] Your balances:",
        "[BANK] Account Number: 1234567890",
        "[BANK] Pyreals: 1,482,350,900",
        "[BANK] Luminance: 148,220,450",
        "[BANK] Legendary Keys: 12",
        "Your offline experience bonus is now active - 48m 31s remaining.",
        "Points: 12 available, 30 lifetime earned.",
        "=== Level Leaderboard (Top 20) ===\n1. Alpha - 344\n2. Corvane Ashmere - 300",
    ];
    say(&mut h, &mut state, &lines);
    for (i, name) in PAGES.iter().enumerate() {
        h.ui.windows.dreamweave.page = i;
        // The window's own reads have nobody to answer here: they are let go before the picture.
        for _ in 0..1_200 {
            h.ui.windows.dreamweave.wanted.clear();
            h.frame(&state);
        }
        let r = window(&h, WindowId::DreamWeave);
        let file = format!("dreamweave-{}.png", name.to_lowercase());
        write_part(&dir.join(file), &h, &art, Some(r));
    }
}

/// Each custom server's Overview and Server page, into `server-<id>-<page>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_every_server_s_window_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::servers::{self, Page};
    let Some(dir) = folder() else {
        return;
    };
    for about in servers::all() {
        let (mut h, art) = drawn();
        let state = on(about.id);
        h.frame(&state);
        h.ui.windows.open(WindowId::Server, 0.0);
        for (page, name) in [(Page::Overview, "overview"), (Page::Server, "server")] {
            h.ui.windows.server_window.page = page;
            for _ in 0..30 {
                h.frame(&state);
            }
            let r = window(&h, WindowId::Server);
            let file = format!("server-{}-{name}.png", about.id);
            write_part(&dir.join(file), &h, &art, Some(r));
        }
    }
}

/// The shared bank and leaderboards pages, filled by the tests' made-up server.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_shared_bank_and_leaderboards_for_a_person_to_look_at() {
    use crate::server_pages::{Shown, FELLOWSHIPS, QUEST_BONUS};
    use pyreal_horizon::ui::panels::servers::bank::Act;
    use pyreal_horizon::ui::panels::servers::Page;
    let Some(dir) = folder() else {
        return;
    };
    let (h, art) = drawn();
    let mut s = Shown::new(h);
    let shot = |s: &mut Shown, name: &str| {
        s.frames(2);
        let r = window(&s.h, WindowId::Server);
        write_part(&dir.join(format!("shared-{name}.png")), &s.h, &art, Some(r));
    };
    s.turn(Page::Own(0));
    s.frames(60);
    shot(&mut s, "bank-reading");
    s.frames(700);
    s.turn(Page::Server);
    s.read_bank();
    s.says(&[
        "Deposited 412,000 luminance",
        "Withdrew 25 legendary keys - 1 25-use key(s)",
        "Received 500,000 Pyreals from Maelis Thorne (offline)",
    ]);
    let now = s.h.ui.time;
    let ages = [35.0, 3_540.0, 43_200.0];
    for (said, age) in s.bank.borrow_mut().said.iter_mut().zip(ages) {
        said.0 = now - age;
    }
    shot(&mut s, "bank-deposit");
    {
        let mut b = s.bank.borrow_mut();
        (b.act, b.amount, b.to) = (Act::Send, "500,000".into(), "Maelis Thorne".into());
    }
    s.frames(2);
    s.press("Transfer");
    shot(&mut s, "bank-transfer");
    {
        let mut b = s.bank.borrow_mut();
        (b.act, b.currency, b.amount) = (Act::Withdraw, 4, "10".into());
    }
    s.says(&["You must wait 3 more second(s) before using this bank command again."]);
    shot(&mut s, "bank-refused");
    s.frames(300);
    s.press("Currency");
    shot(&mut s, "bank-list");
    s.frames(900);
    s.turn(Page::Overview);
    shot(&mut s, "overview-cards");
    s.frames(300);
    s.turn(Page::Own(1));
    s.sent(10);
    s.says(&QUEST_BONUS);
    s.frames(200);
    shot(&mut s, "leaderboards");
    s.show_finder();
    s.sent(10);
    s.says(&FELLOWSHIPS);
    s.frames(200);
    let r = window(&s.h, WindowId::Social);
    write_part(&dir.join("shared-finder.png"), &s.h, &art, Some(r));
}

/// Dark Destiny's Overview as its answers fill it, and its fellowships in the Social window.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_dark_destiny_s_pages_for_a_person_to_look_at() {
    use crate::server_dark_destiny::{Shown, ASKING};
    let Some(dir) = folder() else {
        return;
    };
    let shot = |s: &Shown, art: &Art, id: WindowId, name: &str| {
        let r = window(&s.h, id);
        write_part(
            &dir.join(format!("dark-destiny-{name}.png")),
            &s.h,
            art,
            Some(r),
        );
    };
    let new = || {
        let (h, art) = drawn();
        (Shown::new(h), art)
    };
    let (mut s, art) = new();
    s.open(WindowId::Server);
    s.frames(30);
    shot(&s, &art, WindowId::Server, "waiting");
    s.answer(10, "This command has been disabled.");
    shot(&s, &art, WindowId::Server, "refused");
    let (mut s, art) = new();
    s.in_fellowship(0x5000_0001);
    s.open(WindowId::Server);
    s.answer(10, "Current world population: 23");
    s.press("Show Missing Monsters");
    s.says(&["resendobjs: re-sent 6 object(s) to Corvane Ashmere (within 40m)."]);
    s.says(&[ASKING]);
    s.frames(180);
    shot(&s, &art, WindowId::Server, "leader");
    s.press("Who May Join");
    s.frames(2);
    shot(&s, &art, WindowId::Server, "choices");
    let (mut s, art) = new();
    s.open(WindowId::Social);
    s.answer(6, "");
    shot(&s, &art, WindowId::Social, "finder");
}

/// Each page of Infinite Leaftide's window from its server's answers, its fellowships and its
/// option, into `leaftide-<page>.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_infinite_leaftide_for_a_person_to_look_at() {
    use crate::leaftide_pages::Shown;
    use pyreal_horizon::ui::panels::servers::{leaftide, Page};
    let Some(dir) = folder() else {
        return;
    };
    let (h, art) = drawn();
    let mut s = Shown::new(h);
    let shot = |s: &mut Shown, id: WindowId, name: &str| {
        s.h.move_to(-100.0, -100.0);
        s.run(1);
        let r = window(&s.h, id);
        write_part(
            &dir.join(format!("leaftide-{name}.png")),
            &s.h,
            &art,
            Some(r),
        );
    };
    let server = WindowId::Server;
    for (page, name) in [
        (Page::Overview, "overview"),
        (Page::Own(leaftide::BOUNTIES), "bounties"),
        (Page::Own(leaftide::BONUSES), "bonuses"),
        (Page::Own(leaftide::AUGMENTATIONS), "augmentations"),
        (Page::Own(leaftide::BANK), "bank"),
        (Page::Own(leaftide::LEADERBOARDS), "leaderboards"),
        (Page::Server, "server"),
    ] {
        s.turn(page);
        s.run(15);
        shot(&mut s, server, name);
    }
    s.turn(Page::Own(leaftide::BOUNTIES));
    s.run(1);
    s.bounty("Abandon", 2);
    s.says(&["Abandoning your bounty #2 forfeits it and its reward: Tusker Hunt -> Mystery reward (412/500 in VoD). To abandon it, type /bounty abandon 2 again within 30 seconds. To keep it, do nothing."]);
    shot(&mut s, server, "bounties-abandon");
    s.turn(Page::Own(leaftide::BONUSES));
    s.run(1);
    let list = s.server.borrow().bonuses.list_button.expect("List Quests");
    s.click(list);
    assert!(s.run(16).contains(&"/qb list".to_owned()));
    shot(&mut s, server, "bonuses-list");
    s.social();
    s.run(8);
    shot(&mut s, WindowId::Social, "finder");
    s.in_fellowship(Some("Valley of Death"));
    s.says(&["You joined the Valley of Death fellowship with everyone here. Type /autofellow off to leave it."]);
    shot(&mut s, WindowId::Social, "area-fellowship");
    s.h.ui.windows.close(WindowId::Social);
    s.h.ui.windows.open(WindowId::Options, 0.0);
    let tab = pyreal_horizon::ui::panels::options::tab::INTERFACE;
    s.h.ui.windows.options_page.tab = tab;
    s.h.ui.windows.options_page.scroll[tab] = f32::MAX;
    shot(&mut s, WindowId::Options, "options");
}
