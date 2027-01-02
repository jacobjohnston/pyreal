//! RynthSuite's DreamWeave window: offered and open only on DreamWeave, every page drawn, its
//! data read quietly when it opens, and the window shut elsewhere.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::dreamweave::native;
use pyreal_horizon::ui::panels::WindowId;

use crate::Harness;

fn on(server: Option<&str>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        host: "play.acdreamweave.com".into(),
        address: "play.acdreamweave.com:9000".into(),
        world: Some("DreamWeave".into()),
        server_id: server.map(Into::into),
        ..GameState::default()
    }
}

/// The chat lines this frame sent.
fn sent(requests: &[UiRequest]) -> Vec<String> {
    requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::ChatLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The DreamWeave window's key pressed once, with `state`.
fn press_dreamweave_key(h: &mut Harness, state: &GameState) {
    h.input
        .actions
        .push(pyreal_client_contract::actions::pyreal::TOGGLE_DREAMWEAVE.0);
    h.frame(state);
}

#[test]
fn the_dreamweave_key_opens_and_shuts_its_window_on_dreamweave() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    press_dreamweave_key(&mut h, &state);
    assert!(h.ui.windows.is_open(WindowId::DreamWeave), "from its key");
    press_dreamweave_key(&mut h, &state);
    assert!(
        !h.ui.windows.is_open(WindowId::DreamWeave),
        "and shut by it"
    );
    assert_eq!(
        pyreal_horizon::ui::hud::window_key_action(WindowId::DreamWeave),
        Some(pyreal_client_contract::actions::pyreal::TOGGLE_DREAMWEAVE.0)
    );
}

#[test]
fn the_dreamweave_key_does_nothing_on_another_server() {
    for server in [None, Some("frostfell")] {
        let state = on(server);
        let mut h = Harness::with_built_in_art();
        h.frame(&state);
        press_dreamweave_key(&mut h, &state);
        assert!(!h.ui.windows.is_open(WindowId::DreamWeave), "{server:?}");
    }
}

#[test]
fn the_dreamweave_key_does_nothing_with_server_specific_interfaces_off() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.ui.options.server_interfaces = false;
    h.frame(&state);
    h.frame(&state);
    press_dreamweave_key(&mut h, &state);
    assert!(!h.ui.windows.is_open(WindowId::DreamWeave));
}

#[test]
fn the_key_page_lists_the_dreamweave_key_only_on_dreamweave() {
    use pyreal_client_contract::actions::pyreal as a;
    use pyreal_horizon::ui::game::{KeyBindingsView, KeyRow};
    let row = pyreal_input::presentation::ROWS
        .iter()
        .find(|r| r.action_name == "ToggleDreamWeave")
        .expect("a Key Bindings row");
    assert_eq!(row.label, "DreamWeave");
    assert_eq!(row.group, pyreal_input::presentation::Group::Panels);
    assert!(row.shown(), "on the Key Bindings page");
    let listed = |shown| {
        let mut keys = KeyBindingsView {
            rows: [a::TOGGLE_DREAMWEAVE, a::TOGGLE_RYNTHSUITE]
                .into_iter()
                .map(|action| KeyRow {
                    map: 0,
                    action: action.0,
                    group: 0,
                    caption: String::new(),
                    keys: vec![],
                    changed: false,
                })
                .collect(),
            ..KeyBindingsView::default()
        };
        pyreal_horizon::ui::hud::offer_dreamweave_key(&mut keys, shown);
        keys.rows.iter().map(|r| r.action).collect::<Vec<_>>()
    };
    assert_eq!(
        listed(true),
        [a::TOGGLE_DREAMWEAVE.0, a::TOGGLE_RYNTHSUITE.0]
    );
    assert_eq!(listed(false), [a::TOGGLE_RYNTHSUITE.0]);
}

#[test]
fn the_dreamweave_window_stays_with_rynthsuite_off() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.ui.options.rynthsuite = false;
    h.frame(&state);
    h.frame(&state);
    assert!(!h.ui.windows.offers(WindowId::RynthAi));
    assert!(h.ui.windows.offers(WindowId::DreamWeave));
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::DreamWeave));
}

/// Show DreamWeave Interface off: on DreamWeave its window is not offered and shuts, nothing is
/// asked of the server, and its lines read as the server says them; a sign-in code stays hidden.
/// On again, all of it comes back.
#[test]
fn server_specific_interfaces_off_leaves_dreamweave_as_any_other_server() {
    let mut state = on(Some("dreamweave"));
    state.player_id = Some(pyreal_primitives::ObjectId(0x5000_0001));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::DreamWeave), "on by default");
    h.ui.options.server_interfaces = false;
    let mut chat = Vec::new();
    let mut messages = 0;
    for _ in 0..1200 {
        let out = h.frame(&state);
        chat.extend(sent(&out.requests));
        messages += out
            .requests
            .iter()
            .filter(|r| matches!(r, UiRequest::DreamWeaveMessage(_)))
            .count();
    }
    assert!(!h.ui.windows.offers(WindowId::DreamWeave));
    assert!(!h.ui.windows.is_open(WindowId::DreamWeave));
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::DreamWeave), "kept shut");
    // The quest timers' read is every server's, not DreamWeave's.
    chat.retain(|c| c != "/myquests");
    assert_eq!(chat, Vec::<String>::new(), "nothing asked of DreamWeave");
    assert_eq!(messages, 0, "no DreamWeave message sent");
    // Its lines are left as the server says them; a sign-in code is still never shown.
    let mut said = state.clone();
    said.new_chat = [
        "[REALM] id=1 inst=0 eph=0 name=Dereth",
        "You've earned a quest stamp: OlthoiHunting2. (Account total: 186)",
        "[WEB] Launch code: ABCD-1234",
    ]
    .into_iter()
    .map(|t| ChatLine {
        chat_type: 0,
        text: t.into(),
        window: 0,
    })
    .collect();
    h.frame(&said);
    let log: Vec<String> =
        h.ui.hud
            .log
            .lines()
            .iter()
            .map(|l| l.text.clone())
            .collect();
    assert!(
        log.iter()
            .any(|l| l == "[REALM] id=1 inst=0 eph=0 name=Dereth"),
        "{log:?}"
    );
    assert!(log
        .iter()
        .any(|l| l.starts_with("You've earned a quest stamp: OlthoiHunting2")));
    assert!(!log.iter().any(|l| l.contains("Launch code")));
    // On again, the window is offered and its reads and the quest tracker start.
    h.ui.options.server_interfaces = true;
    let mut chat = Vec::new();
    let mut messages = 0;
    for _ in 0..600 {
        let out = h.frame(&state);
        chat.extend(sent(&out.requests));
        messages += out
            .requests
            .iter()
            .filter(|r| matches!(r, UiRequest::DreamWeaveMessage(_)))
            .count();
    }
    assert!(h.ui.windows.offers(WindowId::DreamWeave));
    chat.retain(|c| c != "/myquests");
    assert_eq!(chat.first().map(String::as_str), Some("/realm"));
    assert_eq!(
        messages, 4,
        "the quest tracker, the route feed, the pins and the commands"
    );
}

#[test]
fn the_dreamweave_window_is_offered_only_there_reads_on_opening_and_draws_every_page() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    let mut asked = sent(&h.frame(&state).requests);
    assert!(h.ui.windows.offers(WindowId::DreamWeave));
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    // Where the character is goes first at sign-in, then opening reads the overview: the bank
    // first, quietly, a few seconds apart.
    // The realm's ask gives up after five seconds unanswered here.
    for _ in 0..600 {
        asked.extend(sent(&h.frame(&state).requests));
        if asked.len() == 2 {
            break;
        }
    }
    assert_eq!(asked, ["/realm", "/b"]);
    let mut answered = on(Some("dreamweave"));
    answered.new_chat = vec![
        ChatLine {
            chat_type: 5,
            text: "[BANK] Luminance: 8,904,758".into(),
            window: 0,
        },
        ChatLine {
            chat_type: 5,
            text: "[BANK] Type /bank for the full list of commands.".into(),
            window: 0,
        },
    ];
    h.frame(&answered);
    assert_eq!(h.ui.windows.dreamweave.bank.luminance, Some(8_904_758));
    assert!(!h
        .ui
        .hud
        .log
        .lines()
        .iter()
        .any(|l| l.text.starts_with("[BANK]")));
    for page in 0..native::PAGES.len() {
        h.ui.windows.dreamweave.page = page;
        h.frame(&state);
        assert!(h.ui.windows.is_open(WindowId::DreamWeave), "page {page}");
    }
    // On another server the window shuts and is not offered.
    h.frame(&on(None));
    assert!(!h.ui.windows.is_open(WindowId::DreamWeave));
    assert!(!h.ui.windows.offers(WindowId::DreamWeave));
}

#[test]
fn a_page_number_that_names_no_page_opens_the_overview() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    // A number from before Mods was a page still names a page, and it is drawn.
    for page in 0..native::PAGES.len() {
        h.ui.windows.dreamweave.page = page;
        h.frame(&state);
        assert_eq!(h.ui.windows.dreamweave.page, page);
    }
    // One past the last, or far past it, shows the Overview.
    for page in [native::PAGES.len(), 99, usize::MAX] {
        h.ui.windows.dreamweave.page = page;
        h.frame(&state);
        assert_eq!(h.ui.windows.dreamweave.page, native::OVERVIEW_PAGE);
        assert!(h.ui.windows.is_open(WindowId::DreamWeave), "page {page}");
    }
    // Each page has its own mark and name.
    assert_eq!(native::PAGES[native::SERVER_PAGE], "Server");
    assert_eq!(native::PAGES[native::MODS_PAGE], "Mods");
}

/// The Server page open, and the middle of button `i` of its guides and news.
fn the_server_page() -> (Harness, GameState, impl Fn(usize) -> (f32, f32)) {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.dreamweave.page = native::SERVER_PAGE;
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    for _ in 0..3 {
        h.frame(&state);
    }
    let k = h.ui.layout_scale(h.screen);
    let r =
        h.ui.windows
            .rects(k)
            .into_iter()
            .find(|(id, _)| *id == WindowId::DreamWeave)
            .map(|(_, r)| r)
            .expect("the DreamWeave window is open");
    #[allow(clippy::cast_precision_loss)]
    let at = move |i: usize| (r.x + (105.0 + 171.0 * i as f32) * k, r.y + 195.0 * k);
    (h, state, at)
}

#[test]
fn the_server_page_opens_dreamweave_s_guides_and_patch_notes() {
    use pyreal_client_contract::UiRequest;
    use pyreal_horizon::ui::panels::dreamweave::server::GUIDES;
    let (mut h, state, at) = the_server_page();
    for (i, (label, url, says)) in GUIDES.into_iter().enumerate() {
        let (x, y) = at(i);
        h.move_to(x, y);
        h.frame(&state);
        let tip = h.ui.windows.tip().cloned();
        assert_eq!(tip, Some((label.to_owned(), vec![says.to_owned()])));
        h.press();
        let mut asked = h.frame(&state).requests;
        h.release();
        asked.extend(h.frame(&state).requests);
        let link = UiRequest::ChatLinkClicked(url.to_owned());
        assert!(asked.contains(&link), "{label}: {asked:?}");
    }
}

/// An instrument: the Server page's links with a tooltip, into
/// `<PYREAL_UI_SHOTS>/dreamweave-server-links.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_server_page_s_links_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let (mut h, state, at) = the_server_page();
    let art = h.ui.art.clone();
    let (x, y) = at(2);
    h.move_to(x, y);
    for _ in 0..60 {
        h.frame(&state);
    }
    crate::ui_shots::write(&dir.join("dreamweave-server-links.png"), &h, &art);
}

#[test]
fn the_quest_tracker_is_subscribed_once_in_the_world_and_its_feed_read() {
    use pyreal_client_model::server_feed::FeedMessage;
    let mut state = on(Some("dreamweave"));
    state.player_id = Some(pyreal_primitives::ObjectId(0x5000_0001));
    let mut h = Harness::with_built_in_art();
    let mut sent = Vec::new();
    for _ in 0..3 {
        sent.extend(
            h.frame(&state)
                .requests
                .into_iter()
                .filter_map(|r| match r {
                    // The others' asks have tests of their own.
                    UiRequest::DreamWeaveMessage(b) if matches!(b[0], 0x0C | 0x14) => Some(b),
                    _ => None,
                }),
        );
    }
    // The tracker at version 11, then the route feed, once.
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], [0x0C, 0, 0x57, 0x44, 11, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(sent[1], [0x14, 0, 0x57, 0x44, 1, 0, 0, 0, 0, 0, 0, 0]);
    // A tracked quest, version 6, no steps, no pin, no sub-steps.
    let mut quest = vec![1u8, 0, 0xFF, 0, 0, 0, 0, 0];
    for s in ["q", "The Quest", "", ""] {
        quest.extend(u16::try_from(s.len()).unwrap().to_le_bytes());
        quest.extend(s.as_bytes());
    }
    quest.extend([0, 0, 0, 0, 1, 0, 0, 0]);
    let mut body = vec![6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    body.extend(u16::try_from(quest.len()).unwrap().to_le_bytes());
    body.extend(quest);
    body.extend([0, 0, 0, 0]);
    state.dreamweave_feed = vec![FeedMessage {
        seq: 1,
        opcode: 0x4457_000D,
        body: body.into(),
    }];
    h.frame(&state);
    let t =
        h.ui.windows
            .dreamweave
            .quests
            .tracked
            .clone()
            .expect("a tracked quest");
    assert_eq!(t.title, "The Quest");
}

/// The busy mark's gold points drawn this frame.
fn busy_points(h: &Harness) -> usize {
    let gold = h.ui.art.fill_colour(pyreal_horizon::ui::kit::BUSY_GOLD) & 0x00FF_FFFF;
    h.list
        .quads
        .iter()
        .filter(|q| {
            q.tex.is_none()
                && (q.turn - std::f32::consts::FRAC_PI_4).abs() < 1e-4
                && q.colour & 0x00FF_FFFF == gold
        })
        .count()
}

/// A DreamWeave line from the server.
fn says(state: &GameState, lines: &[&str]) -> GameState {
    let mut s = state.clone();
    s.new_chat = lines
        .iter()
        .map(|t| ChatLine {
            chat_type: 5,
            text: (*t).into(),
            window: 0,
        })
        .collect();
    s
}

/// Frames until `done`, at most ten seconds of them.
fn until(h: &mut Harness, state: &GameState, done: impl Fn(&Harness) -> bool) {
    for _ in 0..600 {
        if done(h) {
            return;
        }
        h.frame(state);
    }
    panic!("not within ten seconds");
}

/// What DreamWeave answers to `command` for a character with three abilities, one of them in
/// neither of the lists that show an ability's kind.
fn abilities_answer(command: &str) -> &'static [&'static str] {
    match command {
        "/abilities" => &[
            "Your class abilities:  [skill/affinity/gear]",
            "  Archer Training 1/3  10 skills  [10/0/0]",
            "  Enhanced Missile Weapons 1/3  +10 skills  [10/0/0]",
            "  Multishot 1/3  60% extra arrow  [60/0/0]",
            "  limits: extra arrow damage 60/100%",
            "Points: 0 available, 3 lifetime earned.",
        ],
        "/abilities all" => &[
            "Class abilities:",
            "  Bulwark (bulwark) - rank 0/3, next rank costs 1 point",
            "  Multishot (multishot) - rank 1/3, next rank costs 1 point",
            "  Enhanced Skills: 1 available, 1 learned - see /abilities enhanced skills",
            "Points: 0 available, 3 lifetime earned.",
        ],
        "/abilities enhanced" => &[
            "-- Enhanced Skill (1/1 learned) --",
            "  Enhanced Missile Weapons (enhanced_missileweapons) - rank 1/3, next rank costs 1 point",
            "Buy a rank from a class trainer and confirm the price.",
            "Points: 0 available, 3 lifetime earned.",
        ],
        "/abilities token list" => &[
            "Class ability tokens (bought from a trainer):",
            "  Multishot (multishot) - your rank 1/3",
            "      tier 1: 1 class ability point",
            "      tier 2: 1 class ability point",
            "      tier 3: 1 class ability point",
            "  Archer Training (archer_training) - your rank 1/3",
            "      tier 1: 1 class ability point",
            "      tier 2: 1 class ability point",
            "      tier 3: 1 class ability point",
            "  Enhanced Missile Weapons (enhanced_missileweapons) - your rank 1/3",
            "      tier 1: 1 class ability point",
            "      tier 2: 1 class ability point",
            "      tier 3: 1 class ability point",
            "  Damage Rating (damage_rating) - your rank 0/3",
            "      tier 1: 1 class ability point",
            "Points: 0 available, 3 lifetime earned.",
        ],
        "/abilities points" => &["Points: 0 available, 3 lifetime earned."],
        "/abilities info archer_training" => &[
            "Archer Training (archer_training)",
            "  Raises four skills.",
            "Rank 1: +10 to each",
            "  Max rank: 3. Cost per rank: 1, 1, 1. Your rank: 1.",
        ],
        "/realm" => &["[REALM] id=1 inst=0 eph=0 name=Dereth"],
        _ => &[],
    }
}

/// Frames with DreamWeave answering until the window has nothing left to read; what it sent.
fn read_abilities(h: &mut Harness, state: &GameState) -> Vec<String> {
    let mut asked = Vec::new();
    let mut next = state.clone();
    for _ in 0..90 * 60 {
        let new = sent(&h.frame(&next).requests);
        next = state.clone();
        if let Some(command) = new.last() {
            next = says(state, abilities_answer(command));
        }
        asked.extend(new);
        let dw = &h.ui.windows.dreamweave;
        if !asked.is_empty() && dw.asking.is_none() && dw.wanted.is_empty() {
            return asked;
        }
    }
    panic!("still reading after ninety seconds: {asked:?}");
}

#[test]
fn an_ability_in_neither_of_the_server_s_kinds_is_learned_and_read_quietly() {
    use pyreal_horizon::ui::panels::dreamweave::catalog::{LEARNED_TAB, SKILLS_TAB};
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.dreamweave.page = native::ABILITIES_PAGE;
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    let asked = read_abilities(&mut h, &state);
    let times = |c: &str| asked.iter().filter(|a| *a == c).count();
    assert_eq!(times("/abilities"), 1, "{asked:?}");
    assert_eq!(times("/abilities token list"), 1, "{asked:?}");
    let dw = &h.ui.windows.dreamweave;
    let c = &dw.catalog;
    let names = |tab| -> Vec<&str> {
        let shown = c.listed(tab).into_iter();
        shown.map(|i| c.abilities[i].display.as_str()).collect()
    };
    assert_eq!(
        names(LEARNED_TAB),
        ["Multishot", "Archer Training", "Enhanced Missile Weapons"]
    );
    assert_eq!(
        names(SKILLS_TAB),
        ["Archer Training", "Enhanced Missile Weapons"]
    );
    // The ranks held cost every point spent.
    let spent: u32 = c
        .abilities
        .iter()
        .flat_map(|a| a.costs.iter().take(a.rank as usize))
        .sum();
    assert_eq!(
        dw.abilities
            .earned
            .zip(dw.abilities.available)
            .map(|(e, a)| e - a),
        Some(spent)
    );
    // None of it showed in the chat.
    let log = h.ui.hud.log.lines();
    assert!(!log
        .iter()
        .any(|l| l.text.contains("Archer Training") || l.text.contains("tier ")));
    // Its command name is known, so what it does can be read.
    let i = c.abilities.iter().position(|a| a.name == "archer_training");
    h.ui.windows
        .dreamweave
        .choose_ability(i.expect("a command name"));
    let asked = read_abilities(&mut h, &state);
    assert!(asked.contains(&"/abilities info archer_training".to_owned()));
    let a = &h.ui.windows.dreamweave.catalog.abilities[i.expect("a command name")];
    assert_eq!(a.info, ["Raises four skills.", "Rank 1: +10 to each"]);
}

/// An instrument: the Abilities page with a Training ability learned and chosen, under each tab
/// that lists it, into `<PYREAL_UI_SHOTS>/dreamweave-abilities-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_learned_abilities_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::dreamweave::catalog::{LEARNED_TAB, SKILLS_TAB};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut state = on(Some("dreamweave"));
    state.level = 74;
    let mut h = Harness::with_built_in_art();
    if let Some(dats) = std::env::var_os("PYREAL_TEST_DAT_DIR") {
        use pyreal_horizon::art::AcArt as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        h.ui.art.set_ac_store(std::sync::Arc::new(store));
    }
    h.frame(&state);
    h.ui.windows.dreamweave.page = native::ABILITIES_PAGE;
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    read_abilities(&mut h, &state);
    let dw = &mut h.ui.windows.dreamweave;
    let archer =
        |a: &pyreal_horizon::ui::panels::dreamweave::catalog::Ability| a.name == "archer_training";
    let i = dw.catalog.abilities.iter().position(archer);
    dw.choose_ability(i.expect("a command name"));
    read_abilities(&mut h, &state);
    let art = h.ui.art.clone();
    for (tab, name) in [(LEARNED_TAB, "learned"), (SKILLS_TAB, "skills")] {
        h.ui.windows.dreamweave.ability_filter = tab;
        h.frame(&state);
        h.frame(&state);
        let file = dir.join(format!("dreamweave-abilities-{name}.png"));
        crate::ui_shots::write(&file, &h, &art);
    }
}

#[test]
fn the_overview_switches_the_offline_bonus_off_and_on_once_its_state_is_read() {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.dreamweave.page = native::OVERVIEW_PAGE;
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    let press = |h: &mut Harness, line: Option<&str>| {
        if let Some(line) = line {
            h.frame(&says(&state, &[line]));
        }
        h.frame(&state);
        let r = h.ui.windows.dreamweave.bonus_button;
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        let mut got = h.frame(&state).chat;
        h.press();
        got.extend(h.frame(&state).chat);
        h.release();
        got.extend(h.frame(&state).chat);
        got.retain(|c| c.starts_with("/offlinebonus "));
        got
    };
    assert!(press(&mut h, None).is_empty(), "not read yet");
    let banked = "Your offline experience bonus is now idle and banking again - 3h 10m stored.";
    assert_eq!(press(&mut h, Some(banked)), ["/offlinebonus off"]);
    let off = "Your offline experience bonus is now disabled. It keeps growing.";
    assert_eq!(press(&mut h, Some(off)), ["/offlinebonus on"]);
}

#[test]
fn the_busy_mark_shows_while_a_read_is_pending_and_goes_when_it_ends() {
    use pyreal_horizon::ui::quiet::Ask;
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.dreamweave.page = native::BANK_PAGE;
    // The sale proceeds switch is known, so the Bank page reads only the bank.
    h.ui.windows.dreamweave.proceeds_to_bank = Some(true);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    // Where the character is is read first, and the bank waits its turn: both show the mark.
    assert_eq!(h.ui.windows.dreamweave.asking, Some(Ask::Realm));
    assert!(busy_points(&h) >= 2 * 8, "{}", busy_points(&h));
    h.frame(&says(&state, &["[REALM] id=1 inst=0 eph=0 name=Dereth"]));
    until(&mut h, &state, |h| {
        h.ui.windows.dreamweave.asking == Some(Ask::Bank)
    });
    h.frame(&state);
    assert!(busy_points(&h) >= 2 * 8, "{}", busy_points(&h));
    // The answer comes: the mark goes from the header and the balances.
    let bank = says(
        &state,
        &[
            "[BANK] Your balances:",
            "[BANK] Pyreals: 12,345",
            "[BANK] Luminance: 8,904,758",
            "[BANK] Type /bank for the full list of commands.",
        ],
    );
    h.frame(&bank);
    h.frame(&state);
    assert_eq!(h.ui.windows.dreamweave.asking, None);
    assert!(h.ui.windows.dreamweave.wanted.is_empty());
    assert_eq!(busy_points(&h), 0);
    // Closed, nothing is drawn; opened again, the bank is read again and the mark is back.
    h.ui.windows.close(WindowId::DreamWeave);
    h.frame(&state);
    assert_eq!(busy_points(&h), 0);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&state);
    h.frame(&state);
    assert!(busy_points(&h) >= 8, "{}", busy_points(&h));
    // Unanswered, the read gives up and the mark stops.
    until(&mut h, &state, |h| {
        h.ui.windows.dreamweave.asking == Some(Ask::Bank)
    });
    until(&mut h, &state, |h| h.ui.windows.dreamweave.asking.is_none());
    h.frame(&state);
    assert!(h.ui.windows.dreamweave.wanted.is_empty());
    assert_eq!(busy_points(&h), 0);
}

#[test]
fn a_place_in_the_dreamweave_window_is_a_link_that_sets_the_waypoint_there() {
    use pyreal_horizon::ui::panels::dreamweave::links;
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    sample_quests(&mut h.ui.windows.dreamweave.quests);
    let dw = &mut h.ui.windows.dreamweave;
    dw.page = native::QUESTS_PAGE;
    dw.quest_view = 2;
    dw.find_chosen = Some(0);
    h.frame(&state);
    let shown = |h: &Harness| -> Vec<String> {
        let links = &h.ui.windows.dreamweave.links;
        links.iter().map(|(place, _)| place.clone()).collect()
    };
    // Find Quests: the place in who gives the quest.
    assert_eq!(shown(&h), ["12.3N, 45.6E"]);
    // Tracked: the step's place and the way's.
    h.ui.windows.dreamweave.quest_view = 0;
    h.frame(&state);
    assert_eq!(shown(&h), ["33.6S, 72.8E", "33.4S 72.9E"]);
    let (_, r) = h.ui.windows.dreamweave.links[0].clone();
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    let tip = h.ui.windows.tip().cloned().expect("the link's tooltip");
    assert_eq!(tip.0, links::SET_WAYPOINT);
    assert_eq!(tip.1, ["Click to set the waypoint at 33.6S, 72.8E."]);
    assert!(h.ui.windows.waypoints.active.is_none());
    h.press();
    let mut requests = h.frame(&state).requests;
    h.release();
    requests.extend(h.frame(&state).requests);
    let w = h.ui.windows.waypoints.active.clone().expect("the waypoint");
    assert!(
        (w.ns + 33.6).abs() < 1e-9 && (w.ew - 72.8).abs() < 1e-9,
        "{w:?}"
    );
    let said: Vec<&str> = requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::DisplayChatText { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["Waypoint set to 33.6S 72.8E."]);
}

/// DreamWeave's lines for a character at level 344, for the pictures.
fn sample_lines() -> Vec<ChatLine> {
    let sys = |t: &str| ChatLine {
        chat_type: 5,
        text: t.into(),
        window: 0,
    };
    [
        "[BANK] Your balances:",
        "[BANK] Pyreals (shared by every character on this account): 12,345,678",
        "[BANK] Luminance: 8,904,758",
        "[BANK] Legendary Keys: 3",
        "[BANK] Promissory Notes: 14",
        "[BANK] Marks of the Hopeslayer: 220",
        "[BANK] Offline Bonus Time: 48m 31s",
        "[BANK] Type /bank for the full list of commands.",
        "Offline experience bonus: +100% to your combat experience and Luminance for the next 48m 31s, currently being SPENT (draining while you fight).",
        "Points: 12 available, 30 lifetime earned.",
        "Luminance purchases: 5 bought so far; the next point costs 3,051,758 Luminance.",
        "Experience purchases: 2 bought so far; the next point costs 392,000,000,000 experience and you have 1,234,567,890 unassigned.",
        "Class abilities:",
        "  Multi-Shot (multishot) - rank 1/3, next rank costs 4 points",
        "  Riposte (riposte) - rank 3/3 (max)",
        "  Bulwark (bulwark) - rank 0/5, next rank costs 2 points",
        "  Chain Lightning (chainlightning) - rank 0/3, next rank costs 3 points",
        "  Second Wind (secondwind) - rank 2/4, next rank costs 3 points",
        "  Storm Call (stormcall) - [Coming soon]",
        "-- Enhanced Attribute (1/6 learned) --",
        "  Enhanced Strength (enhstrength) - rank 2/10, next rank costs 1 point",
        "  Enhanced Endurance (enhendurance) - rank 0/10, next rank costs 1 point",
        "  Enhanced Coordination (enhcoordination) - rank 0/10, next rank costs 1 point",
        "-- Enhanced Skill (0/2 learned) --",
        "  Enhanced Creature Enchantment (enhanced_creatureenchantment) - rank 0/3, next rank costs 1 point",
        "  Enhanced War Magic (enhanced_warmagic) - rank 0/3, next rank costs 1 point",
        "-- Enhanced Vital (0/3 learned) --",
        "  Enhanced Health (enhhealth) - rank 0/10, next rank costs 1 point",
        "Multi-Shot (multishot)",
        "  Your missile attacks loose extra arrows, bolts or darts at monsters near your target.",
        "Rank 1: one extra missile at 50% damage.",
        "Rank 2: two extra missiles at 50% damage.",
        "Rank 3: two extra missiles at 75% damage.",
        "  Max rank: 3. Cost per rank: 2, 4, 6. Your rank: 1.",
        "=== Level Leaderboard (Top 20) ===\n1. Alpha - 344\n2. Bravo - 330\n3. Tester - 301\n4. Delta - 299\n5. Echo - 290\n6. Foxtrot - 288\n7. Golf - 280",
        "=== Banked Pyreals Leaderboard (Top 20) ===\n1. Rich - 9,000,000,000\n2. Richer - 8,000,000,000\n...\n40. Tester (your account) - 12,345,678",
        "=== Quest Stamps Leaderboard (Top 20) ===\n1. Questor - 412\n...\n12. Tester (you) - 288",
        "[Arena] Top 10 - 1v1:\n1. Duelist (Archer) 1520 (12-3)\n2. Other 1400 (5-5)",
    ]
    .map(sys)
    .to_vec()
}

/// An instrument: the window's pages, the Character menu and a token vendor, into
/// `<PYREAL_UI_SHOTS>/dreamweave-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_dreamweave_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut state = GameState::preview();
    state.in_world = true;
    state.connected = true;
    state.name = "Tester".into();
    state.host = "play.acdreamweave.com".into();
    state.address = "play.acdreamweave.com:9000".into();
    state.world = Some("DreamWeave".into());
    state.server_id = Some("dreamweave".into());
    state.level = 344;
    state.unassigned_xp = 1_234_567_890;
    let mut h = Harness::with_built_in_art();
    // The game's own icons, when its data files are there.
    if let Some(dats) = std::env::var_os("PYREAL_TEST_DAT_DIR") {
        use pyreal_horizon::art::AcArt as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        h.ui.art.set_ac_store(std::sync::Arc::new(store));
    }
    h.frame(&state);
    let mut heard = state.clone();
    heard.new_chat = sample_lines();
    h.frame(&heard);
    let art = h.ui.art.clone();
    // The Character menu, opened from its medallion.
    h.move_to(1666.0, 1042.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("dreamweave-menu.png"), &h, &art);
    h.input.actions.clear();
    h.move_to(900.0, 500.0);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.ui.windows.dreamweave.ability = Some(0);
    sample_quests(&mut h.ui.windows.dreamweave.quests);
    // Its reads have nobody to answer here: they are let go before the pictures.
    for _ in 0..400 {
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
    }
    // The Dailies view between them has an instrument of its own.
    for (view, name) in [(0, "tracked"), (1, "log"), (2, "find"), (4, "stamps")] {
        h.ui.windows.dreamweave.page = native::QUESTS_PAGE;
        h.ui.windows.dreamweave.quest_view = view;
        h.ui.windows.dreamweave.log_chosen = Some(1);
        h.ui.windows.dreamweave.find_chosen = Some(0);
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("dreamweave-quests-{name}.png")), &h, &art);
    }
    // A place in a step under the pointer, with its tooltip.
    h.ui.windows.dreamweave.quest_view = 0;
    h.frame(&state);
    if let Some((_, r)) = h.ui.windows.dreamweave.links.first().cloned() {
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(&dir.join("dreamweave-quests-place-link.png"), &h, &art);
        h.move_to(900.0, 500.0);
    }
    for (i, name) in native::PAGES.iter().enumerate() {
        let name = name.to_lowercase();
        h.ui.windows.dreamweave.page = i;
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("dreamweave-{name}.png")), &h, &art);
    }
    // The Bank's form for a currency that goes in whole, and for keys taken out by their uses.
    h.ui.windows.dreamweave.page = native::BANK_PAGE;
    h.ui.windows.dreamweave.proceeds_to_bank = Some(true);
    for (name, act) in [("bank-keys", 0), ("bank-withdraw-keys", 1)] {
        h.ui.windows.dreamweave.bank_act = act;
        h.ui.windows.dreamweave.bank_cur = 2;
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("dreamweave-{name}.png")), &h, &art);
    }
    h.ui.windows.close(WindowId::DreamWeave);
    // A class trainer selling tokens for class ability points.
    let token = |n: u32, name: &str, price: i32| pyreal_client_contract::view::ShopRow {
        item: pyreal_primitives::ObjectId(0x8000_0100 + n),
        name: name.into(),
        amount: 1,
        max_stack_size: 1,
        stack_size: 1,
        price,
        unit_value: price,
        ..Default::default()
    };
    let mut shop = state.clone();
    shop.shop = Some(pyreal_client_contract::view::ShopView {
        open: true,
        stock: vec![
            token(1, "Multi-Shot Token (Rank 2)", 4),
            token(2, "Bulwark Token (Rank 1)", 2),
            token(3, "Second Wind Token (Rank 3)", 3),
            token(4, "Enhanced Strength Token (Rank 3)", 1),
        ],
        currency: Some(pyreal_client_contract::view::ShopCurrency {
            wcid: 1_001_010,
            name: None,
            plural_name: "Class Ability Points".into(),
            // What the client model counts: the server's count of the points, none carried.
            held: 12,
        }),
        ..Default::default()
    });
    h.frame(&shop);
    h.ui.windows.open(WindowId::Vendor, 0.0);
    h.frame(&shop);
    h.frame(&shop);
    crate::ui_shots::write(&dir.join("dreamweave-vendor.png"), &h, &art);
}

/// An instrument: the window while its reads are out, each page as it opens, into
/// `<PYREAL_UI_SHOTS>/dreamweave-reading-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_dreamweave_window_reading_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut state = on(Some("dreamweave"));
    state.level = 344;
    state.player_id = Some(pyreal_primitives::ObjectId(0x5000_0001));
    let mut h = Harness::with_built_in_art();
    if let Some(dats) = std::env::var_os("PYREAL_TEST_DAT_DIR") {
        use pyreal_horizon::art::AcArt as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        h.ui.art.set_ac_store(std::sync::Arc::new(store));
    }
    let art = h.ui.art.clone();
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    // Each page that reads as it opens.
    for (page, name) in native::PAGES.iter().enumerate() {
        if page == native::SERVER_PAGE {
            continue;
        }
        let name = name.to_lowercase();
        h.ui.windows.dreamweave.page = page;
        h.ui.windows.dreamweave.page_shown(page);
        if page == native::ABILITIES_PAGE {
            for line in [
                "Class abilities:",
                "  Multi-Shot (multishot) - rank 1/3, next rank costs 4 points",
            ] {
                h.ui.windows.dreamweave.catalog.hear(line);
            }
            h.ui.windows.dreamweave.choose_ability(0);
        }
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(
            &dir.join(format!("dreamweave-reading-{name}.png")),
            &h,
            &art,
        );
    }
}

/// Sample quests, as DreamWeave's quest tracker would send them.
fn sample_quests(q: &mut pyreal_horizon::ui::panels::dreamweave::quests::Quests) {
    use pyreal_horizon::ui::panels::dreamweave::quests::{
        CatalogEntry, Kind, Leg, Log, LogEntry, Pin, Route, StampRow, Stamps, Status, Step,
        StepState, Tracked,
    };
    q.subscribed = true;
    q.version = 6;
    let step = |state, text: &str| Step {
        state,
        text: text.into(),
        ..Step::default()
    };
    let mut steps = vec![
        step(
            StepState::Done,
            "Speak with Thread-Guide Oren in the Drift Network",
        ),
        step(
            StepState::Current,
            "Find the Knot's sealed shrines, the first at 33.6S, 72.8E",
        ),
        step(StepState::Todo, "Defeat the Shrine Warden"),
        step(StepState::Todo, "Bring the Warden's sigil to Oren"),
        step(StepState::Todo, "Recover the lost lantern"),
    ];
    steps[1].counter = Some((3, 5));
    steps[4].optional = true;
    steps[4].markable = true;
    q.tracked = Some(Tracked {
        has_quest: true,
        title: "Sealed Shrines of the Knot".into(),
        id: "knot_shrines".into(),
        wiki: "https://wiki.acdreamweave.com/Sealed_Shrines".into(),
        levels: (275, 0),
        kind: Kind::Repeatable,
        tier: 1,
        rewards: vec![
            "2,400,000,000 experience".into(),
            "1 quest stamp".into(),
            "Knotted Cord".into(),
        ],
        steps,
        pin: Some(Pin {
            mode: 1,
            other_realm: false,
            cell: 0xA9B4_0021,
            pos: [84.0, 12.5, 0.0],
            label: "Shrine".into(),
            place: "The Knot".into(),
        }),
        ..Tracked::default()
    });
    q.showing_way = true;
    let leg = |kind, label: &str| Leg {
        kind,
        cell: 0,
        pos: [0.0; 3],
        label: label.into(),
    };
    q.route = Some(Route::Legs {
        current: 1,
        legs: vec![
            leg(3, "Recall: /dn Drift Network"),
            leg(1, "Take Portal to the Knot"),
            leg(0, "Walk to the third shrine at 33.4S 72.9E"),
        ],
    });
    let entry = |title: &str, kind, lo, hi, f: (bool, bool, bool, bool)| LogEntry {
        title: title.into(),
        id: title.to_lowercase(),
        kind,
        levels: (lo, hi),
        tracked: f.0,
        started: f.1,
        complete: f.2,
        eligible: f.3,
        ..LogEntry::default()
    };
    q.log = Some(Log {
        page: 0,
        pages: 3,
        entries: vec![
            entry(
                "Sealed Shrines of the Knot",
                Kind::Repeatable,
                275,
                0,
                (true, true, false, true),
            ),
            entry(
                "The Hunt for Kiree",
                Kind::Daily,
                180,
                275,
                (false, true, false, true),
            ),
            entry(
                "Gromnie Cull",
                Kind::Daily,
                40,
                80,
                (false, true, false, true),
            ),
            entry(
                "A Thread Pulled Loose",
                Kind::Once,
                200,
                0,
                (false, false, false, true),
            ),
            entry(
                "Lost Pages of Ilservian",
                Kind::Once,
                120,
                200,
                (false, false, false, true),
            ),
            entry(
                "The Drift-Door Keeper",
                Kind::Once,
                0,
                0,
                (false, false, true, false),
            ),
            entry(
                "Mhoire Castle Sweep",
                Kind::Daily,
                150,
                250,
                (false, false, false, false),
            ),
        ],
    });
    // A ladder shaped like DreamWeave's: a rung every hundred, crates every 250, four thousand in all.
    let gems = ["Marketplace", "Town Network", "Drift", "Mines", "Plateau"];
    let rows = (1..=4000u32)
        .filter(|t| t % 100 == 0 || t % 500 == 250)
        .map(|t| {
            let mut parts: Vec<String> = Vec::new();
            if t % 100 == 0 {
                parts.push(
                    match t % 1000 / 100 {
                        1 | 3 | 6 | 8 => "Market +5",
                        2 | 7 => "Mule +100",
                        4 | 9 => "Buff +5%",
                        _ => "Pickup +10%",
                    }
                    .into(),
                );
            }
            let gem = t <= 1000 && t % 250 == 0 || t == 100;
            if gem {
                parts.push(format!(
                    "Portal gem: {}",
                    gems[if t == 100 { 0 } else { (t / 250) as usize }]
                ));
            }
            if t % 250 == 0 {
                let tier = ["Low", "Medium", "High", "High"][((t - 1) / 1000) as usize];
                parts.push(format!("{tier} Quest Reward Crate"));
            }
            if t % 1000 == 0 {
                parts.push("Drift Pack".into());
            }
            StampRow {
                threshold: t,
                reached: t <= 1137,
                gem,
                gem_claimed: gem && t <= 500,
                crate_due: t % 250 == 0,
                crate_claimed: t <= 750,
                pack_due: t % 1000 == 0,
                pack_claimed: false,
                label: parts.join(", "),
            }
        })
        .collect();
    q.stamps = Some(Stamps {
        own: 412,
        account: 1137,
        high_water: 1137,
        enabled: true,
        rows,
    });
    let ce = |title: &str, lo, rec, hi, giver: &str| CatalogEntry {
        title: title.into(),
        id: title.to_lowercase(),
        levels: (lo, rec, hi),
        giver: giver.into(),
        rewards: vec!["Experience".into(), "A random weapon".into()],
        ..CatalogEntry::default()
    };
    q.catalog.held = Some([1; 8]);
    q.catalog.entries = vec![
        ce(
            "A Thread Pulled Loose",
            200,
            240,
            0,
            "Thread-Guide Oren at 12.3N, 45.6E",
        ),
        ce("Lost Pages of Ilservian", 120, 160, 200, "Archivist Ulla"),
        ce("Eye of the Remoran", 100, 140, 180, "Captain Vash"),
        ce("Frozen Fury", 250, 275, 0, "Hrolf the Cold"),
    ];
    let st = |eligible, started, group| {
        Some(Status {
            eligible,
            started,
            group,
            kind: Kind::Once,
            ..Status::default()
        })
    };
    q.catalog.status = vec![
        st(true, false, 1),
        st(true, false, 1),
        st(true, true, 0),
        st(false, false, 1),
    ];
}

/// A level 344 character on DreamWeave: its level spans 9,249,274,742 experience on the server's
/// chart past 275.
fn level_344() -> GameState {
    let mut state = on(Some("dreamweave"));
    state.level = 344;
    state.total_xp = 600_303_541_190;
    state.xp_this = Some(6_736_288_498);
    state.xp_next = Some(9_249_274_742);
    state
}

/// Find Quests with two quests paying a share of a level and two paying fixed experience.
fn share_quests(q: &mut pyreal_horizon::ui::panels::dreamweave::quests::Quests) {
    use pyreal_horizon::ui::panels::dreamweave::quests::{CatalogEntry, Kind, Status};
    let ce = |title: &str, lo, giver: &str, rewards: &[&str]| CatalogEntry {
        title: title.into(),
        id: title.to_lowercase(),
        levels: (lo, lo + 20, 0),
        giver: giver.into(),
        rewards: rewards.iter().map(|r| (*r).to_owned()).collect(),
        ..CatalogEntry::default()
    };
    q.subscribed = true;
    q.version = 6;
    q.catalog.held = Some([1; 8]);
    q.catalog.entries = vec![
        ce(
            "Sealed Shrines of the Knot",
            275,
            "Knot-Warden Ise",
            &["2,400,000,000 experience", "1 quest stamp"],
        ),
        ce(
            "A Thread Pulled Loose",
            200,
            "Thread-Guide Oren",
            &["10% of a level's XP", "A random weapon"],
        ),
        ce(
            "Lost Pages of Ilservian",
            120,
            "Archivist Ulla",
            &["30,000,000 XP"],
        ),
        ce(
            "Frozen Fury",
            250,
            "Hrolf the Cold",
            &["100% of a level (max 5,000,000,000 XP)", "Frost Shard"],
        ),
    ];
    let status = Some(Status {
        eligible: true,
        group: 1,
        kind: Kind::Once,
        ..Status::default()
    });
    q.catalog.status = vec![status; 4];
}

/// Find Quests on a level 344 character, sorted by experience, highest first.
fn find_quests_by_experience() -> (crate::Harness, GameState, pyreal_horizon::draw::Rect) {
    let state = level_344();
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    share_quests(&mut h.ui.windows.dreamweave.quests);
    let dw = &mut h.ui.windows.dreamweave;
    (dw.page, dw.quest_view, dw.find_filter) = (native::QUESTS_PAGE, 2, 4);
    (dw.find_sort, dw.find_descending) = (1, true);
    for _ in 0..400 {
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
    }
    let k = h.ui.layout_scale(h.screen);
    let r =
        h.ui.windows
            .rects(k)
            .into_iter()
            .find(|(id, _)| *id == WindowId::DreamWeave)
            .map(|(_, r)| r)
            .expect("the DreamWeave window is open");
    (h, state, r)
}

/// The tooltip over the chosen quest's rewards, found by moving down its details.
fn reward_tip(
    h: &mut crate::Harness,
    state: &GameState,
    r: pyreal_horizon::draw::Rect,
) -> Option<(String, Vec<String>)> {
    let k = h.ui.layout_scale(h.screen);
    let mut y = r.y + 220.0 * k;
    while y < r.bottom() {
        h.move_to(r.x + 420.0 * k, y);
        h.frame(state);
        if let Some(t) = h.ui.windows.tip() {
            return Some(t.clone());
        }
        y += 4.0 * k;
    }
    None
}

#[test]
fn a_share_of_a_level_shows_and_sorts_by_what_it_pays_this_character() {
    let (mut h, state, r) = find_quests_by_experience();
    let k = h.ui.layout_scale(h.screen);
    // The list's top row, highest first: the 100% share held to its cap of 5,000,000,000 beats
    // 2,400,000,000 fixed.
    let mut y = r.y + 225.0 * k;
    while h.ui.windows.dreamweave.find_chosen.is_none() && y < r.y + 320.0 * k {
        h.move_to(r.x + 150.0 * k, y);
        h.frame(&state);
        h.press();
        h.frame(&state);
        h.release();
        h.frame(&state);
        y += 4.0 * k;
    }
    assert_eq!(
        h.ui.windows.dreamweave.find_chosen,
        Some(3),
        "Frozen Fury first"
    );
    let (title, says) = reward_tip(&mut h, &state, r).expect("a tip over the rewards");
    assert_eq!(title, "Experience for This Character");
    assert!(
        says.iter()
            .any(|l| l == "For this character at level 344 it is worth 5,000,000,000 XP."),
        "{says:?}"
    );
    assert!(
        says.iter()
            .any(|l| l == "It pays at most 5,000,000,000 XP."),
        "{says:?}"
    );
    // A tenth of level 344's span on DreamWeave's chart.
    h.ui.windows.dreamweave.find_chosen = Some(1);
    let (_, says) = reward_tip(&mut h, &state, r).expect("a tip over the rewards");
    assert!(
        says.iter()
            .any(|l| l == "For this character at level 344 it is worth 924,927,474 XP."),
        "{says:?}"
    );
    // Fixed experience has no tip.
    h.ui.windows.dreamweave.find_chosen = Some(2);
    assert_eq!(reward_tip(&mut h, &state, r), None);
}

/// An instrument: Find Quests sorted by experience on a level 344 character, with the tooltip over
/// a share of a level, into `<PYREAL_UI_SHOTS>/dreamweave-find-xp*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_find_quests_by_experience_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let (mut h, state, r) = find_quests_by_experience();
    let art = h.ui.art.clone();
    h.ui.windows.dreamweave.find_chosen = Some(1);
    h.frame(&state);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("dreamweave-find-xp.png"), &h, &art);
    if reward_tip(&mut h, &state, r).is_some() {
        crate::ui_shots::write(&dir.join("dreamweave-find-xp-tip.png"), &h, &art);
    }
}

/// Point at the top row of the quest list showing and give its tooltip.
fn row_tip(
    h: &mut crate::Harness,
    state: &GameState,
    r: pyreal_horizon::draw::Rect,
    y: f32,
) -> (String, Vec<String>) {
    let k = h.ui.layout_scale(h.screen);
    h.move_to(r.x + 150.0 * k, r.y + y * k);
    h.frame(state);
    h.frame(state);
    h.ui.windows.tip().cloned().expect("a tip over the row")
}

#[test]
fn pointing_at_a_quest_tells_its_reward_types_and_whether_it_repeats() {
    use pyreal_horizon::ui::panels::dreamweave::quests::{Log, LogEntry};
    let (mut h, state, r) = find_quests_by_experience();
    h.ui.windows.dreamweave.quests.catalog.entries[3].categories = 1 | 1 << 20;
    let (title, says) = row_tip(&mut h, &state, r, 240.0);
    assert_eq!(title, "Frozen Fury");
    assert!(says.iter().any(|l| l == "One-time quest"), "{says:?}");
    let types = "Reward types: Weapons (Heavy), Progress (XP)";
    assert!(says.iter().any(|l| l == types), "{says:?}");
    let colours = h.ui.windows.tip_line_colours().to_vec();
    // The quest log's rows tell the same, by the catalog.
    let dw = &mut h.ui.windows.dreamweave;
    dw.quest_view = 1;
    dw.quests.log = Some(Log {
        pages: 1,
        entries: vec![LogEntry {
            id: "frozen fury".into(),
            title: "Frozen Fury".into(),
            ..LogEntry::default()
        }],
        ..Log::default()
    });
    let (_, log_says) = row_tip(&mut h, &state, r, 205.0);
    assert_eq!(log_says, says);
    assert_eq!(h.ui.windows.tip_line_colours(), colours);
    assert!(colours.iter().any(|c| *c != 0));
}

#[test]
fn a_quest_s_tooltip_is_green_when_ready_yellow_when_waiting_and_red_out_of_level() {
    const GREEN: u32 = 0xFF9F_E08A;
    const YELLOW: u32 = 0xFFFF_CF6A;
    const RED: u32 = 0xFFE8_8A7A;
    let (mut h, mut state, r) = find_quests_by_experience();
    state.wall = 1_798_800_000;
    let mut colours = |h: &mut crate::Harness, level: u32| {
        state.level = level;
        let (_, says) = row_tip(h, &state, r, 240.0);
        let all = h.ui.windows.tip_line_colours().to_vec();
        assert_eq!(all.len(), says.len());
        let of = |start: &str| {
            says.iter()
                .position(|l| l.starts_with(start))
                .map(|i| all[i])
        };
        let standing = ["Available", "Ready in", "Opens at", "Not open"];
        (of("Levels"), standing.into_iter().find_map(of))
    };
    // Frozen Fury, levels 250 and up, best at 270.
    assert_eq!(colours(&mut h, 344), (Some(GREEN), Some(GREEN)));
    assert_eq!(colours(&mut h, 260), (Some(YELLOW), Some(GREEN)));
    let set = |h: &mut crate::Harness,
               f: fn(&mut pyreal_horizon::ui::panels::dreamweave::quests::Status)| {
        let s = h.ui.windows.dreamweave.quests.catalog.status[3].as_mut();
        f(s.expect("a standing"));
    };
    set(&mut h, |s| s.eligible = false);
    assert_eq!(colours(&mut h, 100), (Some(RED), Some(RED)));
    set(&mut h, |s| {
        (s.eligible, s.cooldown, s.group) = (true, true, 2);
        s.available_at = 1_798_800_600;
    });
    assert_eq!(colours(&mut h, 344), (Some(GREEN), Some(YELLOW)));
    set(&mut h, |s| (s.cooldown, s.locked) = (false, true));
    assert_eq!(colours(&mut h, 344), (Some(GREEN), Some(RED)));
}

/// An instrument: Find Quests of a tracker at version 11, by each of its choices, into
/// `<PYREAL_UI_SHOTS>/dreamweave-find-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_find_quests_by_what_they_pay_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::dreamweave::quests::{Amounts, Status};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let (mut h, mut state, r) = find_quests_by_experience();
    state.wall = 1_798_800_000;
    let wall = u32::try_from(state.wall).expect("a time");
    let art = h.ui.art.clone();
    let q = &mut h.ui.windows.dreamweave.quests;
    q.version = 11;
    for (i, s) in q.catalog.status.iter_mut().flatten().enumerate() {
        *s = Status {
            group: 2,
            cooldown: i == 1 || i == 2,
            available_at: if i == 1 { wall + 1_500 } else { wall + 260_000 },
            completed_at: wall - 90_000 * u32::try_from(i + 1).expect("a few"),
            ..*s
        };
    }
    q.catalog.amounts = [
        (2_400_000_000, 1_500, 0),
        (924_927_474, 0, 125_000),
        (30_000_000, 250, 0),
    ]
    .map(|(xp, luminance, notes)| {
        Some(Amounts {
            xp,
            luminance,
            notes,
            stamps: 1,
            up_to: [notes > 0, false, false],
        })
    })
    .to_vec();
    q.stamps = Some(pyreal_horizon::ui::panels::dreamweave::quests::Stamps {
        account: 300,
        high_water: 300,
        enabled: true,
        rows: [100, 250, 500]
            .map(
                |threshold| pyreal_horizon::ui::panels::dreamweave::quests::StampRow {
                    threshold,
                    gem: true,
                    reached: threshold <= 300,
                    ..Default::default()
                },
            )
            .to_vec(),
        ..Default::default()
    });
    for (name, filter, sort) in [("pays", 4, 2), ("cooldown", 3, 0), ("ready", 2, 1)] {
        let dw = &mut h.ui.windows.dreamweave;
        (dw.find_filter, dw.find_sort, dw.find_chosen) = (filter, sort, Some(1));
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("dreamweave-find-{name}.png")), &h, &art);
    }
    let dw = &mut h.ui.windows.dreamweave;
    (dw.find_filter, dw.find_sort) = (4, 1);
    for (e, mask) in dw
        .quests
        .catalog
        .entries
        .iter_mut()
        .zip([1 << 20, 1 << 20 | 0x3f])
    {
        e.categories = mask;
    }
    dw.quests.catalog.entries[1].season = Some(Some((1_790_830_800, 1_800_000_000)));
    let last = &mut dw.quests.catalog;
    last.entries[2].levels = (400, 420, 0);
    last.entries[2].requires = vec!["a thread pulled loose".into()];
    if let Some(s) = &mut last.status[2] {
        (s.cooldown, s.eligible, s.locked, s.completed_at) = (false, false, true, 0);
    }
    for (name, y) in [("ready", 280.0), ("waiting", 320.0), ("shut", 360.0)] {
        for _ in 0..60 {
            row_tip(&mut h, &state, r, y);
        }
        crate::ui_shots::write(
            &dir.join(format!("dreamweave-find-tip-{name}.png")),
            &h,
            &art,
        );
    }
}

/// A character with the affinity skills the guide's pictures and checks read.
fn with_skills(mut state: GameState) -> GameState {
    let skill = |name: &str, value: u32, training: u32| pyreal_horizon::ui::game::Skill {
        name: name.into(),
        value,
        training,
        ..Default::default()
    };
    state.skills = vec![
        skill("Item Tinkering", 400, 3),
        skill("Magic Item Tinkering", 300, 2),
        skill("Assess Creature", 250, 2),
        skill("Alchemy", 5, 1),
    ];
    state
}

/// The guide entry named `name`.
fn guide_entry(name: &str) -> pyreal_horizon::ui::panels::dreamweave::native::guide_page::Entry {
    use pyreal_horizon::ui::panels::dreamweave::guide;
    let i = guide::all()
        .iter()
        .position(|a| a.name == name)
        .expect("in the guide");
    pyreal_horizon::ui::panels::dreamweave::native::guide_page::Entry::Ability(i)
}

#[test]
fn the_ability_guide_draws_every_entry_from_the_character_s_skills_or_an_example() {
    use pyreal_horizon::ui::panels::dreamweave::guide;
    use pyreal_horizon::ui::panels::dreamweave::native::guide_page::{
        standing, Entry, GUIDE_FILTER,
    };
    let state = with_skills(on(Some("dreamweave")));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.ui.windows.dreamweave.page = native::ABILITIES_PAGE;
    h.ui.windows.dreamweave.ability_filter = GUIDE_FILTER;
    h.frame(&state);
    // Every ability and the passives draw, with the character's skills and with an example.
    let entries = (0..guide::all().len())
        .map(Entry::Ability)
        .chain([Entry::Passives]);
    for e in entries {
        for example in [false, true] {
            h.ui.windows.dreamweave.guide_chosen = Some(e);
            h.ui.windows.dreamweave.guide_example = example;
            h.ui.windows.dreamweave.guide_skill = "200".into();
            h.frame(&state);
            assert!(h.ui.windows.is_open(WindowId::DreamWeave), "{e:?}");
        }
    }
    // The skill's standing: the character's, then an example's.
    let (a, line) = standing("Item Tinkering", &state, None);
    assert!((a.m() - 1.56).abs() < 1e-9);
    assert_eq!(
        line,
        "Your Item Tinkering: 400 Specialized: x1.56 on this ability's own bonus."
    );
    assert_eq!(
        standing("Magic Item Tinkering", &state, None).1,
        "Your Magic Item Tinkering: 300 Trained: x1.27 on this ability's own bonus.",
        "not taken for Item Tinkering"
    );
    let (a, line) = standing("Alchemy", &state, None);
    assert_eq!(a.m(), 1.0);
    assert_eq!(
        line,
        "Your Alchemy is untrained: no bonus (train it to scale this ability)."
    );
    assert_eq!(
        standing("Cooking", &state, None).1,
        "Cooking: not found in your skills."
    );
    let (a, line) = standing("Run", &state, Some((200, false)));
    assert!((a.m() - 1.18).abs() < 1e-9);
    assert_eq!(line, "Run 200 Trained: x1.18 on this ability's own bonus.");
    // Runic Ward at Item Tinkering 400 Specialized: 9% becomes 14.04% at rank 3.
    let ward = &guide::all()[guide::all()
        .iter()
        .position(|a| a.name == "Runic Ward")
        .unwrap()];
    assert_eq!(
        guide::pair(
            &ward.rows[0],
            ward.rows[0].base(3),
            ward.rows[0].at(3, standing("Item Tinkering", &state, None).0)
        ),
        "9% to 14.04%"
    );
    // A search keeps only what matches.
    h.ui.windows.dreamweave.guide_chosen = Some(guide_entry("Runic Ward"));
    h.ui.windows.dreamweave.guide_search = "ward".into();
    h.frame(&state);
    assert!(h.ui.windows.is_open(WindowId::DreamWeave));
}

/// An instrument: the Ability Guide, an ability with the character's skills and with an example,
/// the passives, a search, and the Abilities page's way into it, into
/// `<PYREAL_UI_SHOTS>/dreamweave-guide-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_ability_guide_for_a_person_to_look_at() {
    use pyreal_horizon::ui::panels::dreamweave::native::guide_page::{Entry, GUIDE_FILTER};
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut state = with_skills(GameState::preview());
    state.in_world = true;
    state.connected = true;
    state.name = "Tester".into();
    state.host = "play.acdreamweave.com".into();
    state.address = "play.acdreamweave.com:9000".into();
    state.world = Some("DreamWeave".into());
    state.server_id = Some("dreamweave".into());
    state.level = 344;
    state.unassigned_xp = 1_234_567_890;
    state = with_skills(state);
    let mut h = Harness::with_built_in_art();
    if let Some(dats) = std::env::var_os("PYREAL_TEST_DAT_DIR") {
        use pyreal_horizon::art::AcArt as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        h.ui.art.set_ac_store(std::sync::Arc::new(store));
    }
    let art = h.ui.art.clone();
    h.frame(&state);
    let mut heard = state.clone();
    heard.new_chat = sample_lines();
    h.frame(&heard);
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    for _ in 0..400 {
        h.ui.windows.dreamweave.wanted.clear();
        h.frame(&state);
    }
    let shots: [(&str, Option<Entry>, bool, &str); 6] = [
        ("start", None, false, ""),
        ("runic-ward", Some(guide_entry("Runic Ward")), false, ""),
        ("multishot-mine", Some(guide_entry("Multishot")), false, ""),
        (
            "multishot-example",
            Some(guide_entry("Multishot")),
            true,
            "",
        ),
        ("passives", Some(Entry::Passives), false, ""),
        ("search", Some(guide_entry("Thorns")), false, "shield"),
    ];
    h.ui.windows.dreamweave.page = native::ABILITIES_PAGE;
    for (name, chosen, example, search) in shots {
        let dw = &mut h.ui.windows.dreamweave;
        dw.ability_filter = GUIDE_FILTER;
        dw.guide_chosen = chosen;
        dw.guide_example = example;
        dw.guide_skill = "500".into();
        dw.guide_specialized = true;
        dw.guide_search = search.into();
        dw.guide_scroll = 0.0;
        dw.guide_detail_scroll = 0.0;
        dw.wanted.clear();
        h.frame(&state);
        h.frame(&state);
        crate::ui_shots::write(&dir.join(format!("dreamweave-guide-{name}.png")), &h, &art);
    }
    // The server's own list, its Multi-Shot chosen, with the button into the guide.
    let dw = &mut h.ui.windows.dreamweave;
    dw.ability_filter = 0;
    dw.ability = Some(0);
    dw.wanted.clear();
    h.frame(&state);
    h.frame(&state);
    crate::ui_shots::write(&dir.join("dreamweave-guide-from-abilities.png"), &h, &art);
}
