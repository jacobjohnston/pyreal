//! The DreamWeave window's Mule page: each control sends DreamWeave's own `/mule` command, five
//! seconds apart; the lists are read quietly and what DreamWeave answers shows on the page; and
//! the page is only there on DreamWeave.

use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState};
use pyreal_horizon::ui::panels::dreamweave::mule::{Level, Scope};
use pyreal_horizon::ui::panels::dreamweave::native::MULE_PAGE;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::quiet::Ask;
use pyreal_horizon::ui::Outcome;

use crate::Harness;

/// The Marketplace, where DreamWeave lets the vault be summoned.
const MARKETPLACE_CELL: u32 = 0x01F5_0021;

fn on(server: Option<&str>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Ethanbow".into(),
        host: "play.acdreamweave.com".into(),
        address: "play.acdreamweave.com:9000".into(),
        world: Some("DreamWeave".into()),
        server_id: server.map(Into::into),
        cell: Some(MARKETPLACE_CELL),
        ..GameState::default()
    }
}

/// The commands a frame sent, quiet asks and the window's own.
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

/// DreamWeave's lines this frame.
fn says(state: &GameState, lines: &[&str]) -> GameState {
    let mut s = state.clone();
    s.new_chat = lines
        .iter()
        .map(|t| ChatLine {
            chat_type: 0,
            text: (*t).into(),
            window: 0,
        })
        .collect();
    s
}

/// The window open on the Mule page, its view `view`, where the character is read and nothing
/// else waits.
fn mule_page(view: usize) -> (Harness, GameState) {
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.frame(&says(&state, &["[REALM] id=1 inst=0 eph=0 name=Dereth"]));
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    let dw = &mut h.ui.windows.dreamweave;
    dw.page = MULE_PAGE;
    dw.mule.view = view;
    dw.mule.salvage = Some(true);
    for _ in 0..3 {
        h.frame(&state);
    }
    h.ui.windows.dreamweave.wanted.clear();
    (h, state)
}

fn control(h: &Harness, key: &str) -> Rect {
    let c = &h.ui.windows.dreamweave.mule.controls;
    c.iter()
        .find(|(k, _)| k == key)
        .unwrap_or_else(|| {
            let names: Vec<&String> = c.iter().map(|(k, _)| k).collect();
            panic!("no {key:?} in {names:?}")
        })
        .1
}

/// Click the control `key`, then frames until a `/mule` command goes (at most eight seconds);
/// the `/mule` commands sent.
fn press(h: &mut Harness, state: &GameState, key: &str) -> Vec<String> {
    let r = control(h, key);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut got = sent(&h.frame(state));
    h.press();
    got.extend(sent(&h.frame(state)));
    h.release();
    got.extend(sent(&h.frame(state)));
    h.move_to(0.0, 0.0);
    for _ in 0..480 {
        if got.iter().any(|c| c.starts_with("/mule")) {
            break;
        }
        got.extend(sent(&h.frame(state)));
    }
    got.retain(|c| c.starts_with("/mule"));
    got
}

#[test]
fn the_vault_view_s_controls_send_their_commands_five_seconds_apart() {
    let (mut h, state) = mule_page(0);
    assert_eq!(press(&mut h, &state, "Summon Vault"), ["/mule"]);
    // DreamWeave takes one vault command every five seconds: the next waits.
    let r = control(&h, "Buy 100 More Entries");
    h.move_to(r.x + 4.0, r.y + 4.0);
    h.press();
    let soon = sent(&h.frame(&state));
    h.release();
    assert!(soon.is_empty(), "{soon:?}");
    let mut later = Vec::new();
    for _ in 0..400 {
        later.extend(sent(&h.frame(&state)));
    }
    assert_eq!(later, ["/mule upgrade"]);
    // The salvage setting, and the open vault's filter once a vault is open.
    assert_eq!(
        press(&mut h, &state, "Combine salvage"),
        ["/mule autosalvage off"]
    );
    assert_eq!(h.ui.windows.dreamweave.mule.salvage, Some(false));
    let opened = says(
        &state,
        &[
            "Vault: 72 of 1000 entries. A whole stack of one item counts as a single entry, however many units it holds.",
            "Ethanbow's Vault[0x800DA672]: BuyRate: 0% SellRate: 0% MaxValue: 2,147,483,647 Buy: Disabled Sell: Disabled",
        ],
    );
    let mut shop = opened.clone();
    shop.shop = Some(pyreal_client_contract::view::ShopView {
        open: true,
        ..Default::default()
    });
    h.frame(&shop);
    let mut shop_now = shop.clone();
    shop_now.new_chat.clear();
    h.ui.windows.dreamweave.mule.filter_text = "sword \"x\"".into();
    h.frame(&shop_now);
    assert_eq!(press(&mut h, &shop_now, "Show"), ["/mule search sword x"]);
    let filtered = says(
        &shop_now,
        &["Vault filter \"sword x\": 12 of 72 entries shown."],
    );
    h.frame(&filtered);
    assert_eq!(press(&mut h, &shop_now, "Show All"), ["/mule search"]);
    // A vault shared with this character opens by its owner's name, quoted.
    h.frame(&says(
        &shop_now,
        &["Dark Anarchy has shared their vault with you - use /mule \"Dark Anarchy\" to open it. You may deposit only."],
    ));
    h.frame(&shop_now);
    assert_eq!(
        press(&mut h, &shop_now, "Open Dark Anarchy"),
        ["/mule \"Dark Anarchy\""]
    );
    let m = &h.ui.windows.dreamweave.mule;
    assert_eq!(
        (m.used, m.cap, m.open.as_deref()),
        (Some(72), Some(1000), Some("Ethanbow"))
    );
}

#[test]
fn summoning_is_offered_only_in_the_marketplace() {
    let (mut h, mut state) = mule_page(0);
    state.cell = Some(0xA9B4_0021);
    h.frame(&state);
    let got = press(&mut h, &state, "Summon Vault");
    assert!(got.is_empty(), "{got:?}");
}

#[test]
fn the_search_view_asks_quietly_and_reads_the_answer_into_its_list() {
    let (mut h, state) = mule_page(1);
    h.ui.windows.dreamweave.mule.search_text = "armoredillo".into();
    h.frame(&state);
    assert_eq!(
        press(&mut h, &state, "Search"),
        ["/mule search all armoredillo"]
    );
    assert_eq!(h.ui.windows.dreamweave.asking, Some(Ask::MuleSearch));
    let answer = says(
        &state,
        &[
            "Your mule: 1 match(es)",
            "  Armoredillo Hide x12",
            "Dark Anarchy's mule: 14 match(es)",
            "  Armoredillo Hide x220",
            "  +13 more - /mule search \"Dark Anarchy\" armoredillo",
            "15 match(es) in 2 mule(s).",
        ],
    );
    h.frame(&answer);
    h.frame(&state);
    let s =
        h.ui.windows
            .dreamweave
            .mule
            .search
            .clone()
            .expect("the answer");
    assert_eq!(s.vaults.len(), 2);
    assert_eq!(s.vaults[1].more, 13);
    // The answer stays out of the chat.
    assert!(!h
        .ui
        .hud
        .log
        .lines()
        .iter()
        .any(|l| l.text.contains("match(es)")));
    // Another vault's rest opens that vault filtered to the words; the other scopes say so.
    assert_eq!(
        press(&mut h, &state, "Show in Vault Dark Anarchy"),
        ["/mule search \"Dark Anarchy\" armoredillo"]
    );
    press(&mut h, &state, "Your vault");
    assert_eq!(h.ui.windows.dreamweave.mule.scope, Scope::Mine);
    assert_eq!(
        press(&mut h, &state, "Search"),
        ["/mule search mine armoredillo"]
    );
    h.frame(&says(
        &state,
        &["No matches for \"armoredillo\" in 1 mule(s)."],
    ));
    press(&mut h, &state, "One vault");
    h.ui.windows.dreamweave.mule.owner_text = "Borin".into();
    h.frame(&state);
    assert_eq!(
        press(&mut h, &state, "Search"),
        ["/mule search Borin armoredillo"]
    );
}

#[test]
fn the_sharing_view_reads_who_can_use_the_vault_and_changes_it() {
    let (mut h, state) = mule_page(0);
    h.ui.windows.dreamweave.mule.view = 2;
    h.ui.windows.dreamweave.mule_shown();
    let mut got = Vec::new();
    for _ in 0..400 {
        got.extend(sent(&h.frame(&state)));
    }
    got.retain(|c| c.starts_with("/mule"));
    assert_eq!(got, ["/mule access"]);
    h.frame(&says(
        &state,
        &[
            "Your vault is shared with:",
            "  Ethangar (deposit and withdraw)",
            "  Dark Anarchy (deposit only)",
        ],
    ));
    for _ in 0..90 {
        h.frame(&state);
    }
    assert_eq!(h.ui.windows.dreamweave.asking, None);
    assert!(!h
        .ui
        .hud
        .log
        .lines()
        .iter()
        .any(|l| l.text.contains("deposit only")));
    assert_eq!(
        press(&mut h, &state, "Allow Withdraw Dark Anarchy"),
        ["/mule grant \"Dark Anarchy\" withdraw"]
    );
    h.frame(&says(&state, &["Dark Anarchy may now deposit to and withdraw from your vault. This grant covers only that character."]));
    h.frame(&state);
    assert_eq!(
        press(&mut h, &state, "Deposit Only Ethangar"),
        ["/mule grant Ethangar"]
    );
    // Remove asks first.
    let none = press(&mut h, &state, "Remove Ethangar");
    assert!(none.is_empty(), "{none:?}");
    assert_eq!(
        h.ui.windows.dreamweave.mule.removing.as_deref(),
        Some("Ethangar")
    );
    // Enter answers the question with Stop Sharing.
    h.input.keys.push(pyreal_horizon::ui::input::vk::ENTER);
    h.frame(&state);
    assert_eq!(h.ui.windows.dreamweave.mule.removing, None);
    let mut revoke = Vec::new();
    for _ in 0..400 {
        revoke.extend(sent(&h.frame(&state)));
    }
    assert_eq!(revoke, ["/mule revoke Ethangar"]);
    h.ui.windows.dreamweave.mule.share_name = "Borin".into();
    h.ui.windows.dreamweave.mule.share_withdraw = true;
    h.frame(&state);
    assert_eq!(
        press(&mut h, &state, "Share"),
        ["/mule grant Borin withdraw"]
    );
    let a =
        h.ui.windows
            .dreamweave
            .mule
            .access
            .clone()
            .expect("the list");
    assert_eq!(a[1].level, Some(Level::Withdraw));
}

#[test]
fn the_activity_view_reads_the_log_quietly_and_again_when_asked() {
    let (mut h, state) = mule_page(0);
    h.ui.windows.dreamweave.mule.view = 3;
    h.ui.windows.dreamweave.mule_shown();
    let mut got = Vec::new();
    for _ in 0..400 {
        got.extend(sent(&h.frame(&state)));
    }
    got.retain(|c| c.starts_with("/mule"));
    assert_eq!(got, ["/mule log"]);
    h.frame(&says(
        &state,
        &[
            "Recent vault activity:",
            "  2026-12-18 15:44:50Z Ethanbow Withdraw Pyreal Mote x6",
        ],
    ));
    for _ in 0..90 {
        h.frame(&state);
    }
    let log = h.ui.windows.dreamweave.mule.log.clone().expect("the log");
    assert_eq!(log[0].verb(), "Took out");
    assert_eq!(press(&mut h, &state, "Read Again"), ["/mule log"]);
}

#[test]
fn the_mule_page_and_its_reading_are_only_on_dreamweave() {
    let mut h = Harness::with_built_in_art();
    let elsewhere = on(Some("levistras"));
    h.frame(&elsewhere);
    assert!(!h.ui.windows.offers(WindowId::DreamWeave));
    h.ui.windows.open(WindowId::DreamWeave, 0.0);
    h.frame(&says(
        &elsewhere,
        &["Vault: 72 of 1000 entries. A whole stack of one item counts as a single entry, however many units it holds."],
    ));
    h.frame(&elsewhere);
    assert!(!h.ui.windows.is_open(WindowId::DreamWeave));
    assert_eq!(h.ui.windows.dreamweave.mule.used, None);
    assert!(h.ui.windows.dreamweave.mule.controls.is_empty());
    // On DreamWeave the page is one of the window's.
    assert_eq!(
        pyreal_horizon::ui::panels::dreamweave::native::PAGES[MULE_PAGE],
        "Mule"
    );
}

/// An instrument: the Mule page's four views with sample answers, into
/// `<PYREAL_UI_SHOTS>/dreamweave-mule-{vault,search,sharing,activity}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_mule_page_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let (mut h, mut state) = mule_page(0);
    state.wall = 1_797_610_000;
    state.level = 180;
    state.utc_offset = -8 * 3600;
    let mut shop = state.clone();
    // A vault's shop the Vendor window doesn't show, out of the pictures' way.
    shop.shop = Some(pyreal_client_contract::view::ShopView::default());
    let lines = [
        "Vault: 72 of 1000 entries. A whole stack of one item counts as a single entry, however many units it holds.",
        "Ethanbow's Vault[0x800DA672]: BuyRate: 0% SellRate: 0% MaxValue: 2,147,483,647 Buy: Disabled Sell: Disabled",
        "Vault filter \"sword\": 12 of 72 entries shown.",
        "Auto-combine of partial salvage is ON for your vault.",
        "Dark Anarchy has shared their vault with you - use /mule \"Dark Anarchy\" to open it. You may deposit and withdraw.",
        "Borin has shared their vault with you - use /mule Borin to open it. You may deposit only.",
        "Your vault is shared with:",
        "  Ethangar (deposit and withdraw)",
        "  Ethancook (deposit and withdraw)",
        "  Dark Anarchy (deposit only)",
        "Recent vault activity:",
        "  2026-12-18 15:44:50Z Ethanbow Withdraw Pyreal Mote x6",
        "  2026-12-18 15:26:01Z Ethanbow Deposit Salvaged Steel x1",
        "  2026-12-18 15:26:01Z (vault fold) Combine Salvaged Steel (combined into x1)",
        "  2026-12-18 10:14:59Z Ethangar Deposit Ancient Armoredillo Hide x3",
        "  2026-12-18 10:03:06Z Ethangar Deposit Shadow Pearl x20",
        "  2026-12-17 22:10:00Z Ethanbow Grant Dark Anarchy (deposit only)",
        "  2026-12-17 21:00:00Z Ethanbow Revoke Borin",
        "  2026-12-15 19:00:00Z Dark Anarchy Deposit Mana Scarab x100",
        "  2026-12-15 18:30:00Z Ethancook Withdraw Infused Amber Shard x2",
        "Your mule: 3 match(es)",
        "  Armoredillo Hide x12",
        "  Ancient Armoredillo Hide x3",
        "  Armoredillo Spine x40",
        "Dark Anarchy's mule: 14 match(es)",
        "  Armoredillo Hide x220",
        "  Armoredillo Spine x95",
        "  +12 more - /mule search \"Dark Anarchy\" armoredillo",
        "Borin's mule: still loading - try again in a moment.",
        "17 match(es) in 2 mule(s).",
        "Dark Anarchy may now deposit to your vault. They can see everything in it, but cannot take anything out. This grant covers only that character.",
    ];
    h.frame(&says(&shop, &lines));
    let mut quiet = shop.clone();
    quiet.new_chat.clear();
    {
        let m = &mut h.ui.windows.dreamweave.mule;
        m.filter_text = "sword".into();
        m.search_text = "armoredillo".into();
        m.queue.clear();
    }
    h.ui.windows.dreamweave.wanted.clear();
    for (view, name) in ["vault", "search", "sharing", "activity"]
        .iter()
        .enumerate()
    {
        h.ui.windows.dreamweave.mule.view = view;
        for _ in 0..30 {
            h.frame(&quiet);
            h.ui.windows.dreamweave.wanted.clear();
        }
        let r =
            h.ui.windows
                .rects(1.0)
                .into_iter()
                .find(|(id, _)| *id == WindowId::DreamWeave)
                .map(|(_, r)| r);
        crate::ui_shots::write_part(
            &dir.join(format!("dreamweave-mule-{name}.png")),
            &h,
            &h.ui.art.clone(),
            r,
        );
    }
}
