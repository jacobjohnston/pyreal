//! The DreamWeave window's Market page: the listings come from the market's website, read when
//! the page shows, on Refresh and when the search, kind or order changes, never more often;
//! a listing's details show over it; buying, listing and taking down ask first and send the
//! player's own `/market` command; and none of it is there off DreamWeave.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::dreamweave::market::{Answer, Call, BROWSE_FRESH, SITE};
use pyreal_horizon::ui::panels::dreamweave::native::{MARKET_PAGE, PAGES};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

const BROWSE: &str = include_str!("market-browse.html");
const LISTING: &str = include_str!("market-listing.html");

fn on(server: Option<&str>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Ethanbow".into(),
        host: "play.acdreamweave.com".into(),
        address: "play.acdreamweave.com:9000".into(),
        world: Some("DreamWeave".into()),
        server_id: server.map(Into::into),
        ..GameState::default()
    }
}

/// The commands a frame sent, quiet asks and the player's own.
fn sent(out: &Outcome) -> Vec<String> {
    let mut lines: Vec<String> = out
        .requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::ChatLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    lines.extend(out.chat.iter().cloned());
    lines
}

/// DreamWeave's message `text` this frame.
fn says(state: &GameState, text: &str) -> GameState {
    let mut s = state.clone();
    s.new_chat = vec![ChatLine {
        chat_type: 0,
        text: text.into(),
        window: 0,
    }];
    s
}

/// The window open on the Market page, its view `view`, where the character is read and nothing
/// else waits.
fn market_page(view: usize) -> (Harness, GameState) {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&says(&state, "[REALM] id=1 inst=0 eph=0 name=Dereth"));
    let dw = &mut h.ui.windows.dreamweave;
    dw.page = MARKET_PAGE;
    dw.market.view = view;
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    for _ in 0..3 {
        h.frame(&state);
    }
    h.ui.windows.dreamweave.wanted.retain(|a| {
        matches!(
            a,
            pyreal_horizon::ui::quiet::Ask::MarketVault
                | pyreal_horizon::ui::quiet::Ask::MarketMine
                | pyreal_horizon::ui::quiet::Ask::MarketHistory
        )
    });
    (h, state)
}

/// The website requests waiting, taken.
fn calls(h: &mut Harness) -> Vec<Call> {
    std::mem::take(&mut h.ui.windows.dreamweave.market.outbox)
}

/// Answer `call` with `body`.
fn answer(h: &mut Harness, call: &Call, body: &str) {
    let now = h.ui.time;
    h.ui.windows.dreamweave.market.answer(
        Answer {
            id: call.id,
            result: Ok((200, body.to_owned())),
        },
        now,
    );
}

/// `seconds` of frames, the commands they sent.
fn wait(h: &mut Harness, state: &GameState, seconds: f64) -> Vec<String> {
    let mut got = Vec::new();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for _ in 0..(seconds * 60.0) as usize {
        got.extend(sent(&h.frame(state)));
    }
    got
}

/// Frames until a `/market` command goes, at most `seconds`: the `/market` commands sent.
fn until_market(h: &mut Harness, state: &GameState, seconds: f64) -> Vec<String> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for _ in 0..(seconds * 60.0) as usize {
        let mut got = sent(&h.frame(state));
        got.retain(|c| c.starts_with("/market"));
        if !got.is_empty() {
            return got;
        }
    }
    Vec::new()
}

fn control(h: &Harness, key: &str) -> Rect {
    let c = &h.ui.windows.dreamweave.market.controls;
    c.iter()
        .find(|(k, _)| k == key)
        .unwrap_or_else(|| {
            let names: Vec<&String> = c.iter().map(|(k, _)| k).collect();
            panic!("no {key:?} in {names:?}")
        })
        .1
}

/// Click the control `key`; the commands the click's frames sent.
fn click(h: &mut Harness, state: &GameState, key: &str) -> Vec<String> {
    let r = control(h, key);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut got = sent(&h.frame(state));
    h.press();
    got.extend(sent(&h.frame(state)));
    h.release();
    got.extend(sent(&h.frame(state)));
    h.move_to(0.0, 0.0);
    got.extend(sent(&h.frame(state)));
    got
}

/// The page shown with the website's two listings.
fn with_listings() -> (Harness, GameState) {
    let (mut h, state) = market_page(0);
    let c = calls(&mut h);
    assert_eq!(c.len(), 1, "read when shown");
    answer(&mut h, &c[0], BROWSE);
    h.frame(&state);
    (h, state)
}

#[test]
fn the_market_tab_is_there_on_dreamweave_only_and_reads_nothing_elsewhere() {
    assert_eq!(PAGES[MARKET_PAGE], "Market");
    // Another server, or Server-Specific Interfaces off: no window, no reads, no commands.
    for (server, interfaces) in [
        (Some("frostfell"), true),
        (None, true),
        (Some("dreamweave"), false),
    ] {
        let state = on(server);
        let mut h = Harness::with_built_in_art();
        h.ui.options.server_interfaces = interfaces;
        h.frame(&state);
        h.ui.windows.dreamweave.page = MARKET_PAGE;
        h.ui.windows.open(WindowId::DreamWeave, 0.0);
        let got = wait(&mut h, &state, 5.0);
        assert!(!h.ui.windows.is_open(WindowId::DreamWeave), "{server:?}");
        assert!(calls(&mut h).is_empty(), "{server:?} {interfaces}");
        assert!(!got.iter().any(|c| c.starts_with("/market")), "{got:?}");
        // A market line there is only chat.
        h.frame(&says(
            &state,
            "[MARKET] Your vault:\n1. 12 x Salvaged Steel",
        ));
        assert!(h.ui.windows.dreamweave.market.vault.is_none());
    }
    // On DreamWeave the page reads the website once.
    let (mut h, state) = market_page(0);
    let c = calls(&mut h);
    assert_eq!(c.len(), 1);
    assert_eq!(
        c[0].url,
        format!("{SITE}/Browse?Query.SortBy=newest&Query.Descending=True")
    );
    wait(&mut h, &state, 2.0);
    assert!(calls(&mut h).is_empty(), "one read at a time");
}

#[test]
fn the_rows_show_what_is_for_sale_and_the_search_kind_and_order_read_again() {
    let (mut h, state) = with_listings();
    let m = &h.ui.windows.dreamweave.market;
    let rows = m.shown();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (
            rows[0].name.as_str(),
            rows[0].price,
            rows[0].seller.as_str()
        ),
        ("Haebrean Greaves", 5, "Borin")
    );
    assert_eq!(m.browse.as_ref().and_then(|b| b.total), Some(1_804));
    control(&h, "Listing 7558");
    control(&h, "Listing 7001");
    // Typing alone reads nothing; Search does, with the words.
    h.ui.windows.dreamweave.market.search_text = "greaves".into();
    wait(&mut h, &state, 5.0);
    assert!(calls(&mut h).is_empty(), "not while typing");
    click(&mut h, &state, "Search");
    let c = calls(&mut h);
    assert_eq!(c.len(), 1);
    assert!(c[0].url.contains("Query.Text=greaves"), "{}", c[0].url);
    answer(&mut h, &c[0], BROWSE);
    // A kind and an order read again, no closer together than the wait.
    h.ui.windows.dreamweave.market.kind = 1;
    h.frame(&state);
    let c = calls(&mut h);
    assert!(c.is_empty(), "a few seconds apart: {c:?}");
    wait(&mut h, &state, 4.5);
    let c = calls(&mut h);
    assert_eq!(c.len(), 1);
    assert!(c[0].url.contains("Query.ItemType=2"), "{}", c[0].url);
    answer(&mut h, &c[0], BROWSE);
    h.ui.windows.dreamweave.market.sort = 1;
    wait(&mut h, &state, 4.5);
    let c = calls(&mut h);
    assert!(
        c[0].url
            .ends_with("Query.SortBy=price&Query.Descending=False"),
        "{}",
        c[0].url
    );
    answer(&mut h, &c[0], BROWSE);
    wait(&mut h, &state, 10.0);
    assert!(calls(&mut h).is_empty(), "nothing on a timer");
}

/// Click row `row` of the open list under the control `key` (rows are the box's height, from 3
/// points under the list's top edge, 2 points under the box).
fn pick(h: &mut Harness, state: &GameState, key: &str, row: usize) {
    let a = control(h, key);
    #[allow(clippy::cast_precision_loss)]
    let y = a.bottom() + 2.0 + 3.0 + a.h * (row as f32 + 0.5);
    h.move_to(a.x + a.w / 2.0, y);
    h.frame(state);
    h.press();
    h.frame(state);
    h.release();
    h.frame(state);
    h.move_to(0.0, 0.0);
    h.frame(state);
}

#[test]
fn the_kind_and_order_lists_take_a_click() {
    let (mut h, state) = with_listings();
    click(&mut h, &state, "Kind");
    assert_eq!(h.ui.windows.dreamweave.market.open_list, Some(0), "open");
    pick(&mut h, &state, "Kind", 1);
    let m = &h.ui.windows.dreamweave.market;
    assert_eq!(
        (m.kind, m.open_list),
        (1, None),
        "Armor chosen and the list shut"
    );
    click(&mut h, &state, "Sort");
    pick(&mut h, &state, "Sort", 2);
    assert_eq!(h.ui.windows.dreamweave.market.sort, 2, "Highest Price");
    // A press outside an open list shuts it and chooses nothing.
    click(&mut h, &state, "Kind");
    h.move_to(5.0, 5.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    let m = &h.ui.windows.dreamweave.market;
    assert_eq!((m.kind, m.open_list), (1, None));
}

#[test]
fn the_page_reads_again_when_it_shows_after_a_while_and_on_refresh() {
    let (mut h, state) = with_listings();
    // Shown again soon: what it has is fresh.
    h.ui.windows.dreamweave.market.view = 2;
    h.ui.windows.dreamweave.page_shown(MARKET_PAGE);
    h.frame(&state);
    h.ui.windows.dreamweave.market.view = 0;
    h.ui.windows.dreamweave.page_shown(MARKET_PAGE);
    wait(&mut h, &state, 5.0);
    assert!(calls(&mut h).is_empty(), "fresh");
    click(&mut h, &state, "Refresh");
    assert_eq!(calls(&mut h).len(), 1, "Refresh reads at once");
    let (mut h, state) = with_listings();
    wait(&mut h, &state, BROWSE_FRESH + 1.0);
    assert!(calls(&mut h).is_empty(), "not while it stays open");
    h.ui.windows.dreamweave.page_shown(MARKET_PAGE);
    h.frame(&state);
    assert_eq!(calls(&mut h).len(), 1, "old when shown again");
}

#[test]
fn resting_on_a_listing_shows_its_details_from_the_website() {
    let (mut h, state) = with_listings();
    let r = control(&h, "Listing 7558");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    wait(&mut h, &state, 0.6);
    let c = calls(&mut h);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].url, format!("{SITE}/Listing?id=7558&Partial=1"));
    answer(&mut h, &c[0], LISTING);
    h.frame(&state);
    let shown = h.ui.windows.item_details();
    assert_eq!(shown.len(), 1, "drawn as an item's details");
    assert_eq!(shown[0].title, "Haebrean Greaves");
    assert!(shown[0].lines.iter().any(|(l, _)| l == "Armor Level: 281"));
    // Away and back: kept, not read again.
    h.move_to(0.0, 0.0);
    h.frame(&state);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    wait(&mut h, &state, 1.0);
    assert!(calls(&mut h).is_empty());
}

#[test]
fn buy_asks_first_checks_the_price_and_then_sends_the_player_s_buy() {
    let (mut h, state) = with_listings();
    click(&mut h, &state, "Listing 7558");
    assert_eq!(h.ui.windows.dreamweave.market.chosen, Some(7558));
    let got = click(&mut h, &state, "Buy");
    assert!(got.is_empty(), "asks first: {got:?}");
    assert!(h.ui.windows.dreamweave.market.confirm.is_some());
    // Enter answers Buy: the listing's page is read again before anything is sent.
    h.input.keys.push(pyreal_horizon::ui::input::vk::ENTER);
    let got = sent(&h.frame(&state));
    assert!(got.is_empty(), "{got:?}");
    let c = calls(&mut h);
    assert_eq!(c[0].url, format!("{SITE}/Listing?id=7558&Partial=1"));
    answer(&mut h, &c[0], LISTING);
    let got = wait(&mut h, &state, 2.0);
    assert_eq!(got, ["/market buy 7558 1"]);
    h.frame(&says(
        &state,
        "[MARKET] Bought 1 x Haebrean Greaves for 5 MMD. It is in your vault - use /mule to collect it.",
    ));
    let said = h.ui.windows.dreamweave.market.said.clone();
    assert_eq!(
        said,
        Some((
            "Purchased 1 Haebrean Greaves for 5 trade notes. Check your mule's inventory.".into(),
            false
        ))
    );
    // A price that changed since the list was read buys nothing.
    let (mut h, state) = with_listings();
    click(&mut h, &state, "Listing 7558");
    click(&mut h, &state, "Buy");
    h.input.keys.push(pyreal_horizon::ui::input::vk::ENTER);
    h.frame(&state);
    let c = calls(&mut h);
    answer(
        &mut h,
        &c[0],
        &LISTING.replace("5 MMD each", "500 MMD each"),
    );
    let got = wait(&mut h, &state, 2.0);
    assert!(!got.iter().any(|c| c.starts_with("/market buy")), "{got:?}");
    assert!(h
        .ui
        .windows
        .dreamweave
        .market
        .said
        .as_ref()
        .is_some_and(|(t, refused)| *refused && t.contains("500 trade notes")));
    // Escape answers Cancel.
    click(&mut h, &state, "Buy");
    h.input.keys.push(pyreal_horizon::ui::input::vk::ESCAPE);
    h.frame(&state);
    assert!(h.ui.windows.dreamweave.market.confirm.is_none());
    assert!(calls(&mut h).is_empty());
}

#[test]
fn selling_reads_the_mule_again_before_listing_it() {
    let (mut h, state) = market_page(1);
    let got = wait(&mut h, &state, 4.0);
    assert_eq!(got, ["/market vault"], "read when shown");
    let vault = "[MARKET] Your vault:\n1. 12 x Salvaged Steel\n2. 1 x Haebrean Greaves  [listed #7558, 1 at 5 MMD]\nUse /market list <entry#> <price> [count] to sell one.";
    let out = h.frame(&says(&state, vault));
    assert!(sent(&out).is_empty());
    h.frame(&state);
    click(&mut h, &state, "Entry 1");
    assert_eq!(h.ui.windows.dreamweave.market.sell_chosen, Some(1));
    // A listed entry cannot be listed again.
    click(&mut h, &state, "Entry 2");
    assert_eq!(h.ui.windows.dreamweave.market.sell_chosen, Some(1));
    h.ui.windows.dreamweave.market.price_text = "3".into();
    h.ui.windows.dreamweave.market.sell_count_text = "5".into();
    h.frame(&state);
    let got = click(&mut h, &state, "List for Sale");
    assert!(got.is_empty(), "asks first: {got:?}");
    h.input.keys.push(pyreal_horizon::ui::input::vk::ENTER);
    let got = wait(&mut h, &state, 4.0);
    assert_eq!(got, ["/market vault"], "the mule is read again");
    let got = sent(&h.frame(&says(&state, vault)));
    let got = [got, wait(&mut h, &state, 2.0)].concat();
    assert_eq!(got, ["/market list 1 3 5"]);
    h.frame(&says(
        &state,
        "[MARKET] Listed 5 x Salvaged Steel at 3 MMD each. Listing #7600.",
    ));
    assert_eq!(
        h.ui.windows.dreamweave.market.said,
        Some((
            "Listed 5 Salvaged Steel at 3 trade notes each. Listing ID: 7600.".into(),
            false
        ))
    );
    // No price, no listing.
    h.ui.windows.dreamweave.market.price_text.clear();
    h.frame(&state);
    let got = click(&mut h, &state, "List for Sale");
    assert!(h.ui.windows.dreamweave.market.confirm.is_none(), "{got:?}");
}

#[test]
fn the_mule_is_read_again_while_dreamweave_loads_it() {
    let (mut h, state) = market_page(1);
    assert_eq!(wait(&mut h, &state, 4.0), ["/market vault"]);
    let loading = "[MARKET] A vault is unavailable, try again in a moment.";
    // Loaded on the second try: the list comes and the line about loading goes.
    h.frame(&says(&state, loading));
    let got = until_market(&mut h, &state, 14.0);
    assert_eq!(got, ["/market vault"]);
    h.frame(&says(
        &state,
        "[MARKET] Your vault:\n1. 12 x Salvaged Steel",
    ));
    assert!(h.ui.windows.dreamweave.market.vault.is_some());
    assert_eq!(h.ui.windows.dreamweave.market.said, None);
    h.ui.windows
        .dreamweave
        .want(pyreal_horizon::ui::quiet::Ask::MarketVault);
    let got = until_market(&mut h, &state, 14.0);
    assert_eq!(got, ["/market vault"]);
    for _ in 0..pyreal_horizon::ui::panels::dreamweave::market::VAULT_TRIES {
        h.frame(&says(&state, loading));
        let said = h.ui.windows.dreamweave.market.said.clone();
        assert!(said.is_some_and(|(t, refused)| !refused && t.contains("loading")));
        // The window's other timed reads may go first.
        let got = until_market(&mut h, &state, 14.0);
        assert_eq!(got, ["/market vault"], "asked again");
    }
    h.frame(&says(&state, loading));
    let said = h.ui.windows.dreamweave.market.said.clone();
    assert!(
        said.as_ref()
            .is_some_and(|(t, refused)| *refused && t.contains("Summon your mule")),
        "{said:?}"
    );
    let got = until_market(&mut h, &state, 14.0);
    assert!(got.is_empty(), "then it waits for Read Again: {got:?}");
}

#[test]
fn a_mule_entry_shows_the_mule_s_picture_and_details() {
    use pyreal_horizon::ui::panels::dreamweave::mule::{Detail, Stored};
    let (mut h, state) = market_page(1);
    wait(&mut h, &state, 4.0);
    let m = &mut h.ui.windows.dreamweave.mule;
    m.items = Some(vec![
        Stored {
            id: 0x8000_0010,
            name: "Salvaged Steel".into(),
            plural_name: "Salvaged Steel".into(),
            count: 12,
            icon: Some(0x0600_2A1F),
            obj_type: 1 << 30,
            wcid: 0,
        },
        Stored {
            id: 0x8000_0012,
            name: "Mana Scarab".into(),
            plural_name: "Mana Scarabs".into(),
            count: 40,
            icon: Some(0x0600_1F3A),
            obj_type: 4096,
            wcid: 44_769,
        },
        Stored {
            id: 0x8000_0011,
            name: "Haebrean Greaves".into(),
            plural_name: "Haebrean Greaves".into(),
            count: 1,
            icon: Some(0x0600_6C9A),
            obj_type: 2,
            wcid: 0,
        },
    ]);
    m.details.insert(
        0x8000_0011,
        Detail {
            name: "Haebrean Greaves".into(),
            title: "Haebrean Greaves".into(),
            lines: vec![("Armor Level: 281".into(), 0)],
            pieces: Vec::new(),
            assessed_at: 1,
        },
    );
    h.frame(&says(
        &state,
        "[MARKET] Your vault:\n1. 12 x Salvaged Steel\n2. 1 x Haebrean Greaves\n3. 40 x Item 44769",
    ));
    h.frame(&state);
    let r = control(&h, "Entry 2");
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.frame(&state);
    h.frame(&state);
    let shown = h.ui.windows.item_details();
    assert_eq!(shown.len(), 1, "drawn as the mule's item");
    assert_eq!(shown[0].title, "Haebrean Greaves");
    assert!(shown[0].lines.iter().any(|(l, _)| l == "Armor Level: 281"));
    // A stack DreamWeave names only by its weenie class is the mule's item of that class.
    h.move_to(0.0, 0.0);
    h.frame(&state);
    click(&mut h, &state, "Entry 3");
    let m = &h.ui.windows.dreamweave.market;
    assert_eq!(m.sell_chosen, Some(3));
    h.ui.windows.dreamweave.market.price_text = "2".into();
    h.frame(&state);
    click(&mut h, &state, "List for Sale");
    let q =
        h.ui.windows
            .dreamweave
            .market
            .confirm
            .clone()
            .expect("asks first");
    let (_, words, _) = pyreal_horizon::ui::panels::dreamweave::native::market_page::question(&q);
    assert!(
        words.starts_with("List 40 Mana Scarab for 2 trade notes each?"),
        "{words}"
    );
}

#[test]
fn a_listing_is_taken_down_after_asking() {
    let (mut h, state) = market_page(2);
    let got = wait(&mut h, &state, 4.0);
    assert_eq!(got, ["/market mine"]);
    h.frame(&says(
        &state,
        "[MARKET] Your listings (page 1 of 1, 1 active, limit 59):\n#7558  1 x Haebrean Greaves  5 MMD each",
    ));
    h.frame(&state);
    let got = click(&mut h, &state, "Take Down 7558");
    assert!(got.is_empty(), "asks first: {got:?}");
    h.input.keys.push(pyreal_horizon::ui::input::vk::ENTER);
    let got = wait(&mut h, &state, 2.0);
    assert_eq!(got, ["/market delist 7558"]);
    h.frame(&says(&state, "[MARKET] Listing #7558 taken down."));
    let m = &h.ui.windows.dreamweave.market;
    assert!(m.mine.as_ref().is_some_and(|m| m.rows.is_empty()));
    // The list is read again to be sure.
    let got = wait(&mut h, &state, 4.0);
    assert_eq!(got, ["/market mine"]);
}

#[test]
fn the_game_s_search_stands_in_when_the_website_cannot_be_read() {
    let (mut h, state) = market_page(0);
    let c = calls(&mut h);
    let now = h.ui.time;
    h.ui.windows.dreamweave.market.answer(
        Answer {
            id: c[0].id,
            result: Err("offline".into()),
        },
        now,
    );
    h.ui.windows.dreamweave.market.search_text = "greaves".into();
    wait(&mut h, &state, 4.5);
    click(&mut h, &state, "Search");
    let c = calls(&mut h);
    let now = h.ui.time;
    h.ui.windows.dreamweave.market.answer(
        Answer {
            id: c[0].id,
            result: Err("offline".into()),
        },
        now,
    );
    let got = wait(&mut h, &state, 4.0);
    assert_eq!(got, ["/market search greaves"]);
    h.frame(&says(
        &state,
        "[MARKET] Listings matching 'greaves':\n#7558  1 x Haebrean Greaves  5 MMD each  (Borin)\nUse /market buy <listing#> [count].",
    ));
    h.frame(&state);
    control(&h, "Listing 7558");
}

/// The Market page's views drawn for a person to look at, into `PYREAL_UI_SHOTS`; with
/// `PYREAL_TEST_DAT_DIR` the items' pictures too.
#[test]
fn draw_the_market_page_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let page = std::env::var("PYREAL_MARKET_BROWSE")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| BROWSE.to_owned());
    let listing = std::env::var("PYREAL_MARKET_LISTING")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| LISTING.to_owned());
    let (mut h, state) = market_page(0);
    // With the game's data, the items' own pictures.
    if let Some(dats) = std::env::var_os("PYREAL_TEST_DAT_DIR") {
        use pyreal_horizon::art::AcArt as _;
        let store = pyreal_dat::RetailDatStore::open_dir(std::path::Path::new(&dats))
            .expect("the data files open");
        h.ui.art.set_ac_store(std::sync::Arc::new(store));
    }
    let c = calls(&mut h);
    answer(&mut h, &c[0], &page);
    h.ui.windows.dreamweave.bank.balances = vec![(
        "Pyreals (shared by every character on this account)".into(),
        "3,125,000 (12.5 MMD)".into(),
    )];
    let shot = |h: &mut Harness, name: &str| {
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(id, _)| *id == WindowId::DreamWeave)
                .map(|(_, r)| r);
        crate::ui_shots::write_part(&dir.join(name), h, &h.ui.art.clone(), r);
    };
    let first = h.ui.windows.dreamweave.market.shown()[0].id;
    for _ in 0..5 {
        h.frame(&state);
    }
    click(&mut h, &state, &format!("Listing {first}"));
    h.frame(&state);
    shot(&mut h, "dreamweave-market-for-sale.png");
    // Resting on the first row, its details over it.
    let r = control(&h, &format!("Listing {first}"));
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    wait(&mut h, &state, 0.6);
    for c in calls(&mut h) {
        answer(&mut h, &c, &listing);
    }
    h.frame(&state);
    // The details stand taller than the window: the screen around it.
    let r =
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(id, _)| *id == WindowId::DreamWeave)
            .map(|(_, r)| Rect::new(r.x, 0.0, r.w + 200.0, h.screen.1));
    crate::ui_shots::write_part(
        &dir.join("dreamweave-market-details.png"),
        &h,
        &h.ui.art.clone(),
        r,
    );
    h.move_to(0.0, 0.0);
    // The question before a buy.
    click(&mut h, &state, "Buy");
    h.frame(&state);
    shot(&mut h, "dreamweave-market-buy.png");
    h.input.keys.push(pyreal_horizon::ui::input::vk::ESCAPE);
    h.frame(&state);
    // The other views, from DreamWeave's replies.
    let replies = [
        (1, "[MARKET] Your vault:\n1. 12 x Salvaged Steel\n2. 1 x Haebrean Greaves  [listed #7558, 1 at 5 MMD]\n3. 40 x Armoredillo Spine\n4. 1 x Sanguine Baton\n5. 1 x Knorr Academy Girth\n6. 3 x Ancient Armoredillo Hide\nUse /market list <entry#> <price> [count] to sell one."),
        (2, "[MARKET] Your listings (page 1 of 1, 3 active, limit 59):\n#7558  1 x Haebrean Greaves  5 MMD each\n#7561  20 x Mana Scarab  2 MMD each\n#7570  1 x Sanguine Baton  40 MMD each"),
        (3, "[MARKET] Your last 3 market transaction(s):\n2026-12-20 14:03 sold 1 x Knorr Academy Girth for 10 MMD (to Ann, web, completed)\n2026-12-19 09:10 bought 20 x Mana Scarab for 40 MMD (from Borin, ingame, completed)\n2026-12-18 22:41 sold 3 x Salvaged Steel for 9 MMD (to Ethangar, ingame, completed)"),
    ];
    for (view, reply) in replies {
        h.ui.windows.dreamweave.market.view = view;
        h.frame(&says(&state, reply));
        h.ui.windows.dreamweave.wanted.clear();
        if view == 1 {
            // The mule's own items, kept from its storage, with the pictures the listings show.
            let rows = h.ui.windows.dreamweave.market.shown();
            let mule = &mut h.ui.windows.dreamweave.mule;
            mule.items = Some(
                ["Haebrean Greaves", "Sanguine Baton", "Knorr Academy Girth"]
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| {
                        let l = rows.iter().find(|l| l.name == *n)?;
                        Some(pyreal_horizon::ui::panels::dreamweave::mule::Stored {
                            id: 0x8000_0100 + u32::try_from(i).unwrap_or(0),
                            name: l.name.clone(),
                            plural_name: l.name.clone(),
                            count: 1,
                            icon: l.icon,
                            obj_type: pyreal_horizon::ui::panels::dreamweave::market::item_type(
                                &l.kind,
                            ),
                            wcid: 0,
                        })
                    })
                    .collect(),
            );
            h.frame(&state);
            click(&mut h, &state, "Entry 1");
            h.ui.windows.dreamweave.market.price_text = "3".into();
        }
        for _ in 0..5 {
            h.frame(&state);
        }
        let name = ["", "sell", "listings", "history"][view];
        shot(&mut h, &format!("dreamweave-market-{name}.png"));
    }
}
