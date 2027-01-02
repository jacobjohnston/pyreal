//! The DreamWeave window's Mule page: each control sends DreamWeave's own `/mule` command, five
//! seconds apart; the lists are read quietly and what DreamWeave answers shows on the page; and
//! the page is only there on DreamWeave.

use pyreal_client_contract::view::SlotDecoration;
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{Blip, BlipKind, ChatLine, GameState, Item, Relation, Target};
use pyreal_horizon::ui::panels::dreamweave::mule::{Level, Scope};
use pyreal_horizon::ui::panels::dreamweave::mule_style::{Choice, Kind};
use pyreal_horizon::ui::panels::dreamweave::native::mule_fighting::not_beside;
use pyreal_horizon::ui::panels::dreamweave::native::MULE_PAGE;
use pyreal_horizon::ui::panels::WindowId;
use pyreal_horizon::ui::quiet::Ask;
use pyreal_horizon::ui::Outcome;
use pyreal_primitives::ObjectId;

use crate::Harness;

/// The Marketplace, where DreamWeave's mule opens its storage.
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
    // The Inventory window opened with the vault's shop would stand over the page.
    h.ui.options.shop_opens_inventory = false;
    assert_eq!(press(&mut h, &state, "Summon Mule"), ["/mule"]);
    // DreamWeave takes one vault command every five seconds: the next waits.
    let r = control(&h, "Buy 100 More Slots");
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
fn the_mule_is_summoned_anywhere_dismissed_and_its_tooltip_says_where_it_opens_its_storage() {
    let (mut h, mut state) = mule_page(0);
    // Holtburg: DreamWeave sends the fighting mule there, so the button is offered.
    state.cell = Some(0xA9B4_0021);
    h.frame(&state);
    assert_eq!(press(&mut h, &state, "Summon Mule"), ["/mule"]);
    let r = control(&h, "Summon Mule");
    h.move_to(r.x + 4.0, r.y + 4.0);
    h.frame(&state);
    let (title, lines) = h.ui.windows.tip().cloned().expect("the tooltip");
    assert_eq!(title, "Summon Mule");
    assert!(
        lines[1].contains("the Town Network, the Drift Network or a housing settlement"),
        "{lines:?}"
    );
    // A refusal that names the area is what the tooltip says next.
    h.frame(&says(
        &state,
        &["You can only summon your vault vendor in the Marketplace."],
    ));
    h.frame(&state);
    let (_, lines) = h.ui.windows.tip().cloned().expect("the tooltip");
    assert_eq!(lines[1], "In the Marketplace it opens its storage.");
    // Dismiss sends the fighting mule away, and its answer shows on the page.
    assert_eq!(press(&mut h, &state, "Dismiss Mule"), ["/mule dismiss"]);
    h.frame(&says(&state, &["Your mule returns to its stable."]));
    assert_eq!(
        h.ui.windows.dreamweave.mule.said,
        Some(("Your mule returns to its stable.".into(), false))
    );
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
        press(&mut h, &state, "Show in Mule Dark Anarchy"),
        ["/mule search \"Dark Anarchy\" armoredillo"]
    );
    press(&mut h, &state, "Your Mule");
    assert_eq!(h.ui.windows.dreamweave.mule.scope, Scope::Mine);
    assert_eq!(
        press(&mut h, &state, "Search"),
        ["/mule search mine armoredillo"]
    );
    h.frame(&says(
        &state,
        &["No matches for \"armoredillo\" in 1 mule(s)."],
    ));
    press(&mut h, &state, "One Mule");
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
    // The view has no button of its own for it: the window's Refresh reads the log again.
    let controls = &h.ui.windows.dreamweave.mule.controls;
    assert!(!controls.iter().any(|(k, _)| k == "Read Again"));
    assert_eq!(refreshed(&mut h, &state), ["/mule log"]);
}

/// Press the window's Refresh, then nine seconds of frames; the `/mule` commands sent.
fn refreshed(h: &mut Harness, state: &GameState) -> Vec<String> {
    h.ui.windows.dreamweave.refresh_shown();
    let mut got = Vec::new();
    for _ in 0..540 {
        got.extend(sent(&h.frame(state)));
    }
    got.retain(|c| c.starts_with("/mule"));
    got
}

/// A Beast Effigy in the pack: `name`, with `slain` of `most` kills.
fn effigy(id: u32, name: &str, slain: u32, most: u32) -> Item {
    Item {
        id: ObjectId(id),
        name: name.into(),
        decoration: Some(SlotDecoration {
            structure: slain,
            max_structure: most,
            ..SlotDecoration::default()
        }),
        ..Item::default()
    }
}

/// Click the control `key`; the requests it made.
fn click(h: &mut Harness, state: &GameState, key: &str) -> Vec<UiRequest> {
    let r = control(h, key);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut got = h.frame(state).requests;
    h.press();
    got.extend(h.frame(state).requests);
    h.release();
    got.extend(h.frame(state).requests);
    h.move_to(0.0, 0.0);
    got.retain(|r| matches!(r, UiRequest::Use(_) | UiRequest::UseOn { .. }));
    got
}

#[test]
fn the_effigies_view_lists_the_effigies_carried_and_uses_or_attunes_them() {
    let (mut h, mut state) = mule_page(4);
    state.pack = vec![
        Item {
            id: ObjectId(0x8000_0001),
            name: "Mana Stone".into(),
            ..Item::default()
        },
        effigy(0x8000_0002, "Beast Effigy", 0, 50),
        effigy(0x8000_0003, "Beast Effigy (Tusker Guard)", 12, 50),
        effigy(0x8000_0004, "Beast Effigy of the Bokrok Lugian", 50, 50),
    ];
    h.frame(&state);
    let keys: Vec<String> =
        h.ui.windows
            .dreamweave
            .mule
            .controls
            .iter()
            .map(|(k, _)| k.clone())
            .collect();
    // Full first; a filling effigy has nothing to press.
    assert_eq!(
        keys,
        [
            "Summon Mule",
            "Dismiss Mule",
            "Use Bokrok Lugian 2147483652",
            "Attune Blank 2147483650"
        ]
    );
    assert_eq!(
        click(&mut h, &state, "Use Bokrok Lugian 2147483652"),
        [UiRequest::Use(ObjectId(0x8000_0004))]
    );
    // The effigy worn is the row lit, with nothing to press, and the mule's body has its place.
    status_says(&mut h, &state, "Bokrok Lugian");
    assert_eq!(h.ui.windows.dreamweave.mule.swap, None);
    let d = &h.ui.windows.dreamweave;
    assert!(!d.mule.controls.iter().any(|(k, _)| k.starts_with("Use ")));
    let (place, _, near, key) = d.mule_figure.clone().expect("a place for the body");
    assert!(place.w > 0.0 && place.h > 0.0 && near.is_none());
    assert!(key.ends_with("'s Mule as Bokrok Lugian"), "{key}");
    // The mule standing near is the body shown.
    state.mule_near = Some(ObjectId(0x8000_0012));
    h.frame(&state);
    let near =
        h.ui.windows
            .dreamweave
            .mule_figure
            .clone()
            .expect("a place")
            .2;
    assert_eq!(near, Some(ObjectId(0x8000_0012)));
    // With its body shown, dragging it turns it, and the foot under it says so.
    h.ui.windows.dreamweave.mule_figure_shown = true;
    h.frame(&state);
    let place =
        h.ui.windows
            .dreamweave
            .mule_figure
            .clone()
            .expect("a place")
            .0;
    let (x, y) = (place.x + place.w / 2.0, place.y + place.h / 2.0);
    h.move_to(x, y);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.move_to(x + 50.0, y);
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.move_to(0.0, 0.0);
    let turned = h.ui.windows.dreamweave.mule_turn.turned;
    assert!(
        (turned + 50.0 * pyreal_horizon::ui::turn::DEGREES_PER_POINT).abs() < 1e-3,
        "{turned}"
    );
    h.ui.windows.dreamweave.mule_figure_shown = false;
    state.mule_near = None;
    // A blank effigy is attuned to the monster selected, and to nothing else.
    assert!(click(&mut h, &state, "Attune Blank 2147483650").is_empty());
    state.target = Some(Target {
        id: ObjectId(0x8000_00AA),
        name: "Tusker Guard".into(),
        relation: Relation::Hostile,
        ..Target::default()
    });
    h.frame(&state);
    assert_eq!(
        click(&mut h, &state, "Attune Blank 2147483650"),
        [UiRequest::UseOn {
            item: ObjectId(0x8000_0002),
            target: ObjectId(0x8000_00AA),
            equipped: false
        }]
    );
    state.target.as_mut().unwrap().relation = Relation::Npc;
    h.frame(&state);
    assert!(click(&mut h, &state, "Attune Blank 2147483650").is_empty());
}

/// What an effigy used too soon after another answers, as DreamWeave said it on 2026-12-27.
const TOO_SOON: &str = "You have used a vault command too recently. Try again in a few seconds. The form is saved and your mule will wear it at your next /mule.";
const LUGIAN: &str = "Use Bokrok Lugian 2147483652";
const PROWLER: &str = "Use Drudge Prowler 2147483653";

/// Frames until `/mule status` is read back (at most twelve seconds), answered with `form`.
fn status_says(h: &mut Harness, state: &GameState, form: &str) {
    let asked = (0..720).any(|_| sent(&h.frame(state)).iter().any(|c| c == "/mule status"));
    assert!(asked, "the form is read back");
    let level = format!("Your {form} mule is level 10 (32134 XP to level 11).");
    h.frame(&says(
        state,
        &[
            &level,
            "Mule bonus for your account: +130 vault entries, +26 market listings (highest mule level 27).",
            "Monster kills: 0. Mule duel wins: 0.",
        ],
    ));
    h.frame(state);
}

/// The Effigies view with two full effigies, the mule wearing the Bokrok Lugian's form.
fn two_effigies(scale: f32) -> (Harness, GameState) {
    let (mut h, mut state) = mule_page(4);
    at_scale(&mut h, scale);
    state.pack = vec![
        effigy(0x8000_0004, "Beast Effigy of the Bokrok Lugian", 50, 50),
        effigy(0x8000_0005, "Beast Effigy of the Drudge Prowler", 50, 50),
    ];
    h.ui.windows.dreamweave.mule_shown();
    status_says(&mut h, &state, "Bokrok Lugian");
    assert!(!enabled(&h, LUGIAN) && enabled(&h, PROWLER));
    (h, state)
}

#[test]
fn a_switch_of_effigies_waits_for_the_server_and_shows_the_form_read_back() {
    for scale in [1.0, 1.5] {
        let (mut h, state) = two_effigies(scale);
        assert_eq!(
            click(&mut h, &state, PROWLER),
            [UiRequest::Use(ObjectId(0x8000_0005))]
        );
        // Until the form is read back, the row says it is switching and the old one stands.
        h.frame(&state);
        let m = &h.ui.windows.dreamweave.mule;
        assert_eq!(m.worn_form(), Some("Bokrok Lugian"));
        assert!(!m.look_known());
        assert!(!enabled(&h, LUGIAN) && !enabled(&h, PROWLER));
        status_says(&mut h, &state, "Drudge Prowler");
        let m = &h.ui.windows.dreamweave.mule;
        assert!(m.look_known());
        assert_eq!(m.worn_form(), Some("Drudge Prowler"));
        assert!(enabled(&h, LUGIAN) && !enabled(&h, PROWLER));
    }
}

#[test]
fn an_effigy_can_not_be_used_again_until_the_server_s_wait_is_over() {
    let (mut h, state) = two_effigies(1.0);
    // Used from the pack: the game's own line tells of it.
    h.frame(&says(
        &state,
        &["Using the Beast Effigy of the Drudge Prowler"],
    ));
    h.frame(&state);
    h.ui.windows.dreamweave.mule.swap = None;
    h.frame(&state);
    assert!(click(&mut h, &state, PROWLER).is_empty());
    for _ in 0..330 {
        h.frame(&state);
    }
    assert_eq!(
        click(&mut h, &state, PROWLER),
        [UiRequest::Use(ObjectId(0x8000_0005))]
    );
}

#[test]
fn an_effigy_refused_is_shown_as_saved_until_the_mule_is_summoned_in_it() {
    for scale in [1.0, 1.5] {
        let (mut h, state) = two_effigies(scale);
        // Two uses a second apart, as heard on 2026-12-27: the second is refused and its form kept.
        h.frame(&says(
            &state,
            &["Using the Beast Effigy of the Drudge Prowler"],
        ));
        for _ in 0..60 {
            h.frame(&state);
        }
        h.frame(&says(
            &state,
            &["Using the Beast Effigy of the Bokrok Lugian", TOO_SOON],
        ));
        let m = &h.ui.windows.dreamweave.mule;
        assert_eq!(m.said, Some((TOO_SOON.into(), true)));
        assert_eq!(m.saved_form.as_deref(), Some("Bokrok Lugian"));
        status_says(&mut h, &state, "Drudge Prowler");
        // The Prowler is worn, and the Lugian can be used again.
        assert!(enabled(&h, LUGIAN) && !enabled(&h, PROWLER));
        let m = &h.ui.windows.dreamweave.mule;
        assert_eq!(m.worn_form(), Some("Drudge Prowler"));
        assert_eq!((m.swap.clone(), m.look_known()), (None, false));
        // Summoned, the mule comes in the saved form, which is read back too.
        assert_eq!(press(&mut h, &state, "Summon Mule"), ["/mule"]);
        assert_eq!(h.ui.windows.dreamweave.mule.said, None);
        status_says(&mut h, &state, "Bokrok Lugian");
        let m = &h.ui.windows.dreamweave.mule;
        assert_eq!((m.saved_form.as_deref(), m.look_known()), (None, true));
        assert!(!enabled(&h, LUGIAN) && enabled(&h, PROWLER));
    }
}

/// The fighting mule's lines as DreamWeave said them on 2026-12-21.
const SLAIN: &str = "Your mule was slain by another player's mule. Mule kill is OFF for 1 hour: your mule will not fight other players' mules. Type /mk on to fight again sooner.";
const DUELS_ON: &str = "Mule kill ON: your mule will fight other players' mules again.";
const DUELS_OFF: &str = "Mule kill OFF for 60 minutes more: your mule will not fight other players' mules. This only lasts until 1 hour after your mule was killed by another mule, then mule kill turns back on.";

/// The Fighting view's place among the page's views.
const FIGHTING: usize = 5;
const WALL: u64 = 1_797_910_000;

fn blip(id: u32, name: &str, kind: BlipKind) -> Blip {
    Blip {
        id: ObjectId(id),
        dx: 3.0,
        dy: 4.0,
        kind,
        colour: 0,
        shape: 0,
        name: name.into(),
    }
}

/// The interface at `scale`, on a window large enough to offer it.
fn at_scale(h: &mut Harness, scale: f32) {
    h.ui.options.scale = Some(scale);
    h.screen = (1920.0 * scale, 1080.0 * scale);
    assert!((h.ui.layout_scale(h.screen) - scale).abs() < 1e-6);
}

/// Click the control `key`, then nine seconds of frames; the commands sent.
fn commands(h: &mut Harness, state: &GameState, key: &str) -> Vec<String> {
    let r = control(h, key);
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let mut got = sent(&h.frame(state));
    h.press();
    got.extend(sent(&h.frame(state)));
    h.release();
    for _ in 0..540 {
        got.extend(sent(&h.frame(state)));
    }
    h.move_to(0.0, 0.0);
    h.frame(state);
    got.retain(|c| c.starts_with("/mule") || c.starts_with("/mk"));
    got
}

/// Whether the control `key` can be pressed: pressed, it sends something.
fn enabled(h: &Harness, key: &str) -> bool {
    h.ui.windows
        .dreamweave
        .mule
        .controls
        .iter()
        .any(|(k, _)| k == key)
}

#[test]
fn the_fighting_view_turns_duels_on_and_off_with_mk_in_the_hour_after_a_loss() {
    for scale in [1.0, 1.5] {
        let (mut h, mut state) = mule_page(FIGHTING);
        at_scale(&mut h, scale);
        state.wall = WALL;
        h.frame(&state);
        h.frame(&state);
        // No loss: DreamWeave takes no /mk off, so the button does nothing.
        assert!(commands(&mut h, &state, "Turn Off").is_empty());
        h.frame(&says(&state, &[SLAIN]));
        h.frame(&state);
        assert_eq!(commands(&mut h, &state, "Turn On"), ["/mk on"]);
        h.frame(&says(&state, &[DUELS_ON]));
        h.frame(&state);
        let m = &h.ui.windows.dreamweave.mule;
        assert_eq!(m.duels.and_then(|d| d.off_for(WALL)), None);
        assert_eq!(m.said, Some((DUELS_ON.into(), false)));
        assert_eq!(commands(&mut h, &state, "Turn Off"), ["/mk off"]);
        h.frame(&says(&state, &[DUELS_OFF]));
        h.frame(&state);
        assert!(enabled(&h, "Turn On"));
        // The hour over, they are on again with nothing said, and can't be turned off.
        state.wall += 3600;
        h.frame(&state);
        assert!(commands(&mut h, &state, "Turn Off").is_empty());
    }
}

#[test]
fn the_fighting_view_selects_and_assesses_the_character_s_own_mule_near_it() {
    for scale in [1.0, 1.5] {
        let (mut h, mut state) = mule_page(FIGHTING);
        at_scale(&mut h, scale);
        // Another player's mule, and a player with the name, are not it.
        state.targets = vec![
            blip(0x8000_0010, "Borin's Mule", BlipKind::Npc),
            blip(0x5000_0011, "Ethanbow's Mule", BlipKind::Player),
        ];
        h.frame(&state);
        h.frame(&state);
        let press_both = |h: &mut Harness, state: &GameState| {
            let mut got = Vec::new();
            for key in ["Select Mule", "Assess Mule"] {
                let r = control(h, key);
                h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
                got.extend(h.frame(state).requests);
                h.press();
                got.extend(h.frame(state).requests);
                h.release();
                got.extend(h.frame(state).requests);
            }
            h.move_to(0.0, 0.0);
            got.retain(|r| matches!(r, UiRequest::Select(_) | UiRequest::Examine(_)));
            got
        };
        assert!(press_both(&mut h, &state).is_empty());
        state
            .targets
            .push(blip(0x8000_0012, "Ethanbow's Mule", BlipKind::Npc));
        h.frame(&state);
        let mule = ObjectId(0x8000_0012);
        assert_eq!(
            press_both(&mut h, &state),
            [UiRequest::Select(mule), UiRequest::Examine(mule)]
        );
    }
}

#[test]
fn the_fighting_view_reads_the_status_and_the_look_once_and_again_when_asked() {
    let (mut h, state) = mule_page(0);
    h.ui.windows.dreamweave.mule.view = FIGHTING;
    h.ui.windows.dreamweave.mule_shown();
    let mut got = Vec::new();
    for _ in 0..400 {
        got.extend(sent(&h.frame(&state)));
    }
    got.retain(|c| c.starts_with("/mule"));
    assert_eq!(got, ["/mule status"]);
    h.frame(&says(
        &state,
        &[
            "Your Lugian mule is level 122 (13746 XP to level 123).",
            "Mule bonus for your account: +605 vault entries, +121 market listings (highest mule level 122).",
            "Monster kills: 3. Mule duel wins: 6.",
        ],
    ));
    for _ in 0..90 {
        h.frame(&state);
    }
    let s = h.ui.windows.dreamweave.mule.status.clone().expect("read");
    assert_eq!((s.level, s.kills, s.duel_wins), (122, Some(3), Some(6)));
    // The look named, what it can be is read, once.
    h.ui.windows.dreamweave.mule_shown();
    let mut got = Vec::new();
    for _ in 0..1400 {
        got.extend(sent(&h.frame(&state)));
    }
    got.retain(|c| c.starts_with("/mule"));
    assert_eq!(got, ["/mule role", "/mule element"]);
    // The view has no button of its own for it: the window's Refresh reads the status again.
    let controls = &h.ui.windows.dreamweave.mule.controls;
    assert!(!controls.iter().any(|(k, _)| k == "Read Again"));
    assert_eq!(refreshed(&mut h, &state), ["/mule status"]);
    // On the Form view too.
    h.ui.windows.dreamweave.mule.view = 4;
    h.frame(&state);
    assert_eq!(refreshed(&mut h, &state), ["/mule status"]);
}

/// The look's roles and elements, as DreamWeave lists them.
const ROLES: &str =
    "Your Lugian mule can be: mage, melee hybrid, melee fighter. Now: automatic (melee hybrid).";
const ELEMENTS: &str =
    "Your Lugian mule can use, weapon: bludgeoning. Spells: bludgeoning, acid. Now: automatic.";

#[test]
fn the_fighting_view_chooses_the_mule_s_role_and_element_from_its_look_s_lists() {
    for scale in [1.0, 1.5] {
        let (mut h, state) = mule_page(FIGHTING);
        at_scale(&mut h, scale);
        h.frame(&says(&state, &[ROLES, ELEMENTS]));
        h.frame(&state);
        // A press on the list takes the row, not the Element box under it.
        press(&mut h, &state, "Role");
        let role = control(&h, "Role");
        h.move_to(role.x + 20.0, role.bottom() + role.h * 1.5);
        h.frame(&state);
        h.press();
        let mut got = sent(&h.frame(&state));
        h.release();
        h.move_to(0.0, 0.0);
        for _ in 0..480 {
            got.extend(sent(&h.frame(&state)));
        }
        got.retain(|c| c.starts_with("/mule role "));
        assert_eq!(got, ["/mule role mage"]);
        let style = &h.ui.windows.dreamweave.mule.style;
        assert_eq!(style.open, None);
        let shown = style.get(Kind::Role).map(Choice::shown);
        assert_eq!(shown.as_deref(), Some("Mage"));
    }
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
    h.frame(&says(&elsewhere, &[SLAIN]));
    assert_eq!(h.ui.windows.dreamweave.mule.duels, None);
    // On DreamWeave the page is one of the window's.
    assert_eq!(
        pyreal_horizon::ui::panels::dreamweave::native::PAGES[MULE_PAGE],
        "Mule"
    );
}

#[test]
fn the_fighting_view_says_where_the_items_go_while_the_storage_mule_is_near() {
    let mut state = on(Some("dreamweave"));
    let away = "Your fighting mule is not nearby.";
    assert_eq!(not_beside(&state)[0], away);
    // Another character's storage is not it.
    state.targets = vec![blip(0x8000_0010, "Borin's Vault", BlipKind::Npc)];
    assert_eq!(not_beside(&state)[0], away);
    state
        .targets
        .push(blip(0x8000_0012, "Ethanbow's Vault", BlipKind::Npc));
    let said = not_beside(&state);
    assert!(said[0].contains("here for storage"), "{said:?}");
    assert!(said[1].contains("Shop window"), "{said:?}");
}

/// An instrument: the Mule page's Form and Fighting views at two scales with sample answers, the
/// mule near, the storage mule near, then recovering after a lost duel, into
/// `<PYREAL_UI_SHOTS>/dreamweave-mule-{form,near,storage,lost}-{100,150}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_fighting_view_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (scale, percent) in [(1.0, 100), (1.5, 150)] {
        let (mut h, mut state) = mule_page(4);
        at_scale(&mut h, scale);
        state.wall = WALL;
        state.level = 180;
        state.pack = vec![
            effigy(0x8000_0002, "Beast Effigy", 0, 50),
            effigy(0x8000_0003, "Beast Effigy (Tusker Guard)", 12, 50),
            effigy(0x8000_0004, "Beast Effigy of the Bokrok Lugian", 50, 50),
        ];
        h.ui.windows.dreamweave.bank.balances =
            vec![("Marks of the Hopeslayer".into(), "14".into())];
        h.frame(&says(
            &state,
            &[
                "Vault: 390 of 1705 entries. A whole stack of one item counts as a single entry, however many units it holds.",
                "Your Bokrok Lugian mule is level 122 (1213746 XP to level 123).",
                "Mule bonus for your account: +605 vault entries, +121 market listings (highest mule level 122).",
                "Monster kills: 1873. Mule duel wins: 6.",
                ROLES,
                ELEMENTS,
            ],
        ));
        for name in ["form", "form-body", "near", "storage", "lost"] {
            // The frame as it stands with a body in it, which only the device draws.
            h.ui.windows.dreamweave.mule_figure_shown = name == "form-body";
            match name {
                "near" => {
                    h.ui.windows.dreamweave.mule.view = FIGHTING;
                    state.targets = vec![blip(0x8000_0012, "Ethanbow's Mule", BlipKind::Npc)];
                    state.target = Some(Target {
                        id: ObjectId(0x8000_0012),
                        name: "Ethanbow's Mule".into(),
                        relation: Relation::Npc,
                        health: Some(0.62),
                        ..Target::default()
                    });
                }
                "storage" => {
                    state.targets = vec![blip(0x8000_0012, "Ethanbow's Vault", BlipKind::Npc)];
                    state.target = None;
                }
                "lost" => {
                    state.targets.clear();
                    h.frame(&says(&state, &[SLAIN]));
                    state.wall += 14;
                }
                _ => {}
            }
            for _ in 0..30 {
                h.frame(&state);
                h.ui.windows.dreamweave.wanted.clear();
            }
            let r =
                h.ui.windows
                    .rects(scale)
                    .into_iter()
                    .find(|(id, _)| *id == WindowId::DreamWeave)
                    .map(|(_, r)| r);
            crate::ui_shots::write_part(
                &dir.join(format!("dreamweave-mule-{name}-{percent}.png")),
                &h,
                &h.ui.art.clone(),
                r,
            );
        }
    }
}

/// An instrument: the Effigies view while a switch waits and after one is refused, at 100% and
/// 150%, into `<PYREAL_UI_SHOTS>/dreamweave-effigies-{switching,saved}-{100,150}.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_an_effigy_s_switch_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    for (scale, at) in [(1.0, 100), (1.5, 150)] {
        let (mut h, mut state) = two_effigies(scale);
        state.pack.extend([
            effigy(0x8000_0003, "Beast Effigy (Tusker Guard)", 12, 50),
            effigy(0x8000_0002, "Beast Effigy", 0, 50),
        ]);
        h.frame(&says(
            &state,
            &["Using the Beast Effigy of the Drudge Prowler"],
        ));
        let shot = |h: &mut Harness, name: &str| {
            let r = control(h, "Summon Mule");
            h.move_to(r.x + r.w / 2.0, r.bottom() + 60.0);
            h.frame(&state);
            h.frame(&state);
            let r =
                h.ui.windows
                    .rects(scale)
                    .into_iter()
                    .find(|(id, _)| *id == WindowId::DreamWeave)
                    .map(|(_, r)| r);
            crate::ui_shots::write_part(
                &dir.join(format!("dreamweave-effigies-{name}-{at}.png")),
                h,
                &h.ui.art.clone(),
                r,
            );
        };
        shot(&mut h, "switching");
        h.frame(&says(
            &state,
            &["Using the Beast Effigy of the Bokrok Lugian", TOO_SOON],
        ));
        status_says(&mut h, &state, "Drudge Prowler");
        shot(&mut h, "saved");
    }
}

/// An instrument: the Mule page's five other views with sample answers, into
/// `<PYREAL_UI_SHOTS>/dreamweave-mule-{items,search,sharing,activity,form}.png`.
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
    quiet.pack = vec![
        effigy(0x8000_0002, "Beast Effigy", 0, 50),
        effigy(0x8000_0003, "Beast Effigy (Tusker Guard)", 12, 50),
        effigy(0x8000_0005, "Beast Effigy (Mite Scion)", 41, 50),
        effigy(0x8000_0004, "Beast Effigy of the Bokrok Lugian", 50, 50),
    ];
    h.ui.windows.dreamweave.bank.balances = vec![("Marks of the Hopeslayer".into(), "14".into())];
    h.ui.windows.dreamweave.wanted.clear();
    for (view, name) in ["items", "search", "sharing", "activity", "form"]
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
