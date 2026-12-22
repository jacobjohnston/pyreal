//! The Admin window: who has it, what its controls send, and what it does with the replies.

use pyreal_client_contract::actions::pyreal::TOGGLE_ADMIN_WINDOW;
use pyreal_client_contract::UiRequest;
use pyreal_client_model::cmd::admin::admin_command;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{
    ChatLine, GameState, KeyBindingsView, KeyRow, Relation, Target, WorldAim,
};
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::panels::admin::{
    field, offer_admin_key, page, Found, PlaceFilter, Spot, PAGES,
};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::{EraId, ObjectId};

use crate::Harness;

fn player(is_admin: bool) -> GameState {
    GameState {
        in_world: true,
        name: "Tester".into(),
        is_admin,
        ..GameState::default()
    }
}

fn with_target(mut state: GameState) -> GameState {
    state.target = Some(Target {
        id: ObjectId(0x8000_1A2C),
        name: "Drudge Slinker".into(),
        relation: Relation::Hostile,
        ..Target::default()
    });
    state
}

/// The interface with the Admin window open on page `tab`, drawn once.
fn opened(state: &GameState, tab: usize) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open(WindowId::Admin, 0.0);
    h.ui.windows.admin.tab = tab;
    h.frame(state);
    h
}

/// A press and release at `at`, and what the frames sent.
fn click(h: &mut Harness, state: &GameState, r: Rect) -> Vec<UiRequest> {
    h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.press();
    let mut out = h.frame(state).requests;
    h.release();
    out.extend(h.frame(state).requests);
    out
}

/// A press and release of the control that sends `line`.
fn press(h: &mut Harness, state: &GameState, line: &str) -> Vec<UiRequest> {
    h.frame(state);
    let offered = &h.ui.windows.admin.offered;
    let r = offered
        .iter()
        .find(|(l, _)| l == line)
        .unwrap_or_else(|| panic!("nothing sends {line:?}: {offered:?}"))
        .1;
    click(h, state, r)
}

/// Where the list row named `name` was drawn.
fn row(h: &Harness, name: &str) -> Rect {
    let rows = &h.ui.windows.admin.rows;
    rows.iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no row named {name:?}: {rows:?}"))
        .1
}

fn said(requests: &[UiRequest]) -> Vec<&str> {
    requests
        .iter()
        .filter_map(|r| match r {
            UiRequest::ChatLineOnBehalf { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// Every line offered this frame.
fn offered(h: &Harness) -> Vec<String> {
    h.ui.windows
        .admin
        .offered
        .iter()
        .flat_map(|(l, _)| l.lines().map(str::to_owned).collect::<Vec<_>>())
        .collect()
}

fn line(text: &str) -> ChatLine {
    ChatLine {
        chat_type: 0,
        text: text.into(),
        window: 0,
    }
}

#[test]
fn a_player_can_never_have_the_window() {
    let state = player(false);
    let mut h = Harness::new(Default::default());
    h.frame(&state);
    assert!(!h.ui.windows.offers(WindowId::Admin));

    h.input.actions.push(TOGGLE_ADMIN_WINDOW.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Admin), "by its key");

    h.ui.windows.open(WindowId::Admin, 0.0);
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Admin), "opened in any way");

    h.ui.windows.open_by_name("admin");
    h.frame(&state);
    assert!(!h.ui.windows.is_open(WindowId::Admin), "by name");
    assert!(h.ui.windows.admin.offered.is_empty(), "nothing was drawn");
}

#[test]
fn an_administrator_has_it_by_its_key_and_loses_it_with_the_flag() {
    let admin = player(true);
    let mut h = Harness::new(Default::default());
    h.frame(&admin);
    assert!(h.ui.windows.offers(WindowId::Admin));
    h.input.actions.push(TOGGLE_ADMIN_WINDOW.0);
    h.frame(&admin);
    assert!(h.ui.windows.is_open(WindowId::Admin));

    h.frame(&player(false));
    assert!(!h.ui.windows.is_open(WindowId::Admin));
    assert!(!h.ui.windows.offers(WindowId::Admin));
}

#[test]
fn asked_for_by_name_before_the_flag_comes_it_opens_when_the_flag_does() {
    let mut h = Harness::new(Default::default());
    h.ui.windows.open_by_name("admin");
    h.frame(&player(false));
    assert!(!h.ui.windows.is_open(WindowId::Admin));
    h.frame(&player(true));
    assert!(h.ui.windows.is_open(WindowId::Admin));
}

#[test]
fn the_key_page_shows_its_key_only_to_an_administrator() {
    let view = || KeyBindingsView {
        rows: vec![
            KeyRow {
                map: 0,
                action: TOGGLE_ADMIN_WINDOW.0,
                group: 0,
                caption: "Admin Window".into(),
                keys: vec![],
                changed: false,
            },
            KeyRow {
                map: 0,
                action: 1,
                group: 0,
                caption: "Other".into(),
                keys: vec![],
                changed: false,
            },
        ],
        capture: None,
        refused: None,
    };
    let mut keys = view();
    offer_admin_key(&mut keys, true);
    assert_eq!(keys.rows.len(), 2);
    let mut keys = view();
    offer_admin_key(&mut keys, false);
    assert_eq!(keys.rows.len(), 1);
    assert_eq!(keys.rows[0].action, 1);
}

/// The boxes a page's forms need filled before they offer their lines.
const FILLED: [u32; 32] = [
    field::NAME,
    field::AMOUNT,
    field::BOOT_REASON,
    field::ACCOUNT,
    field::DAYS,
    field::HOURS,
    field::MINUTES,
    field::BAN_REASON,
    field::NEW_NAME,
    field::PROPERTY,
    field::PROPERTY_VALUE,
    field::ADJUST_NAME,
    field::ADJUST_BY,
    field::FACTION_RANK,
    field::LEVEL,
    field::FIND,
    field::FIND_AMOUNT,
    field::FIND_NAME,
    field::PLACE,
    field::PALETTE,
    field::TIER,
    field::LOOT_ITEMS,
    field::MATERIAL,
    field::STRUCTURE,
    field::WORKMANSHIP,
    field::MESSAGE,
    field::SHUTDOWN_MESSAGE,
    field::ENVIRONMENT,
    field::EVENT,
    field::SERVER_PROPERTY,
    field::SERVER_VALUE,
    field::ARGUMENTS,
];

#[test]
fn every_control_on_every_page_sends_a_command_the_table_knows() {
    let state = with_target(player(true));
    for (tab, name) in PAGES.iter().enumerate().take(PAGES.len() - 1) {
        for inner in 0..2 {
            let mut h = opened(&state, tab);
            for id in FILLED {
                h.ui.windows.admin.set_field(id, "1");
            }
            h.ui.windows.admin.players_tab = inner;
            h.frame(&state);
            let admin = &h.ui.windows.admin;
            let offered = &admin.offered;
            assert!(offered.len() > 3, "{name} offers {offered:?}");
            for (lines, r) in offered {
                for sent in lines.lines() {
                    let verb = sent
                        .strip_prefix('@')
                        .and_then(|l| l.split(' ').next())
                        .expect("a command");
                    // The client answers `@loc` itself.
                    assert!(
                        verb == "loc" || admin_command(verb).is_some(),
                        "{sent} is not in the table"
                    );
                }
                // Inside the window and clear of the replies.
                let ((w, _), (x, y)) = WindowId::Admin.geometry();
                assert!(r.x >= x && r.right() <= x + w, "{lines} runs off: {r:?}");
                assert!(
                    r.y >= y && r.bottom() <= admin.replies_at.y,
                    "{lines} on {name} runs into the replies: {r:?}"
                );
            }
        }
    }
}

/// Every line the window offers as each page is shown with each of its choices.
fn everything_offered(state: &GameState) -> Vec<String> {
    let mut seen = Vec::new();
    let mut h = opened(state, 0);
    let look = |h: &mut Harness, seen: &mut Vec<String>| {
        h.frame(state);
        h.frame(state);
        seen.extend(offered(h));
    };
    for tab in 0..PAGES.len() {
        h.ui.windows.admin.tab = tab;
        for id in FILLED {
            h.ui.windows.admin.set_field(id, "1");
        }
        look(&mut h, &mut seen);
        match tab {
            page::SPAWN => {
                h.ui.windows.admin.set_field(field::FIND_NAME, "");
                look(&mut h, &mut seen);
                for kit in 0..6 {
                    h.ui.windows.admin.kit = kit;
                    look(&mut h, &mut seen);
                }
            }
            page::TRAVEL => {
                for (place, spot) in [
                    ("holtburg", Spot::PointOfInterest),
                    ("holtburg", Spot::Dungeon),
                    ("37.3s 67w", Spot::Coordinates),
                    ("0x7F0401AD [12.3 -28.4 0.0]", Spot::Location),
                ] {
                    h.ui.windows.admin.set_field(field::PLACE, place);
                    look(&mut h, &mut seen);
                    h.ui.windows.admin.spot = Some(spot);
                    look(&mut h, &mut seen);
                }
                h.ui.windows.admin.set_field(field::PLACE, "holtburg");
                h.ui.windows.admin.spot = None;
                look(&mut h, &mut seen);
            }
            page::ME => {
                for faction in 0..4 {
                    h.ui.windows.admin.faction = faction;
                    look(&mut h, &mut seen);
                }
                for on in [
                    "@god",
                    "@neversaydie on",
                    "@attackable on",
                    "@adminvision on",
                    "@run on",
                ] {
                    press(&mut h, state, on);
                }
                look(&mut h, &mut seen);
            }
            page::SELECTION => {
                for kind in 0..3 {
                    h.ui.windows.admin.adjust_kind = kind;
                    look(&mut h, &mut seen);
                }
            }
            page::PLAYERS => {
                for inner in 0..2 {
                    h.ui.windows.admin.players_tab = inner;
                    for n in 0..6 {
                        h.ui.windows.admin.give = n % 2;
                        h.ui.windows.admin.access = n;
                        look(&mut h, &mut seen);
                    }
                }
            }
            page::SERVER => {
                for everywhere in [false, true] {
                    h.ui.windows.admin.everywhere = everywhere;
                    for kind in 0..4 {
                        h.ui.windows.admin.property_kind = kind;
                        look(&mut h, &mut seen);
                    }
                }
            }
            _ => {}
        }
    }
    seen
}

#[test]
fn every_command_the_old_window_offered_is_still_offered_somewhere() {
    let seen = everything_offered(&with_target(player(true)));
    let has = |want: &str| {
        seen.iter()
            .any(|l| l == want || l.starts_with(&format!("{want} ")))
    };
    let mut missing = Vec::new();
    for want in [
        "@heal",
        "@getinfo",
        "@propertydump",
        "@smite",
        "@delete",
        "@cloak on",
        "@cloak off",
        "@cloak player",
        "@cloak creature",
        "@neversaydie on",
        "@neversaydie off",
        "@attackable on",
        "@attackable off",
        "@adminvision on",
        "@adminvision off",
        "@run on",
        "@run off",
        "@god",
        "@ungod",
        "@buff",
        "@home",
        "@home 1",
        "@save",
        "@save 1",
        "@listplayers",
        "@finger",
        "@teleto",
        "@teletome",
        "@telereturn",
        "@fellowbuff",
        "@grantxp",
        "@grantluminance",
        "@set-characteraccess 1 Player",
        "@set-characteraccess 1 Advocate",
        "@set-characteraccess 1 Sentinel",
        "@set-characteraccess 1 Envoy",
        "@set-characteraccess 1 Developer",
        "@set-characteraccess 1 Admin",
        "@watchmen",
        "@gag",
        "@ungag",
        "@forcelogout",
        "@boot char",
        "@ban",
        "@banlist",
        "@unban",
        "@rename",
        "@tele",
        "@telepoi list",
        "@telepoi holtburg",
        "@teledungeon",
        "@teleloc",
        "@loc",
        "@teleallto",
        "@showstats",
        "@targetloc",
        "@dist",
        "@getenchantments",
        "@resist-info",
        "@generatordump",
        "@vendordump",
        "@turnto",
        "@movetome",
        "@crack",
        "@regen",
        "@getproperty",
        "@setproperty",
        "@modifyvital",
        "@modifyskill",
        "@modifyattr",
        "@portal_bypass",
        "@mrt",
        "@dispel",
        "@pk npk",
        "@pk pk",
        "@pk pkl",
        "@pk free",
        "@faction none",
        "@faction ch",
        "@faction ew",
        "@faction rb",
        "@addallspells",
        "@addalltitles",
        "@delevel",
        "@create",
        "@ci",
        "@createnamed",
        "@ciloot",
        "@cm",
        "@weapons",
        "@inv",
        "@splits",
        "@comps",
        "@food",
        "@currency",
        "@gamecast",
        "@save-world",
        "@world open",
        "@world close",
        "@world close boot",
        "@set-shutdown-interval",
        "@shutdown",
        "@cancel-shutdown",
        "@serverstatus",
        "@serverperformance",
        "@landblockperformance",
        "@netstats",
        "@time",
        "@reload-landblock",
        "@setlbenviron list",
        "@setlbenviron 1",
        "@setglobalenviron 1",
        "@event status",
        "@event start",
        "@event stop",
        "@fetchbool",
        "@fetchlong",
        "@fetchdouble",
        "@fetchstring",
        "@modifybool",
        "@modifylong",
        "@modifydouble",
        "@modifystring",
        "@showprops",
    ] {
        if !has(want) {
            missing.push(want);
        }
    }
    for bare in ["@setlbenviron", "@setglobalenviron"] {
        if !seen.iter().any(|l| l == bare) {
            missing.push(bare);
        }
    }
    assert!(missing.is_empty(), "no longer offered: {missing:?}");
}

/// Whether `inner` lies inside `outer`.
fn inside(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.right() <= outer.right() + 0.5
        && inner.bottom() <= outer.bottom() + 0.5
}

/// The window open on each page, and Players on each of its inner tabs, at `screen`.
fn every_page(state: &GameState, screen: (f32, f32)) -> Vec<(String, Harness)> {
    let mut pages = Vec::new();
    for (tab, name) in PAGES.iter().enumerate() {
        for inner in 0..if tab == page::PLAYERS { 2 } else { 1 } {
            let mut h = Harness::with_built_in_art();
            h.screen = screen;
            h.frame(state);
            h.ui.windows.open(WindowId::Admin, 0.0);
            h.ui.windows.admin.tab = tab;
            h.ui.windows.admin.players_tab = inner;
            h.ui.windows.admin.set_field(field::PLACE, "holt");
            h.ui.windows.admin.set_field(field::FIND, "drudge");
            h.frame(state);
            h.frame(state);
            pages.push((format!("{name} {inner}"), h));
        }
    }
    pages
}

fn nothing_overlaps(state: &GameState) {
    for screen in [(1920.0, 1080.0), (800.0, 600.0)] {
        for (name, h) in every_page(state, screen) {
            let laid_out = &h.ui.windows.admin.laid_out;
            assert!(!laid_out.is_empty(), "{name}");
            for (n, a) in laid_out.iter().enumerate() {
                for b in &laid_out[n + 1..] {
                    let apart = a.right() <= b.x
                        || b.right() <= a.x
                        || a.bottom() <= b.y
                        || b.bottom() <= a.y;
                    assert!(apart, "{name} at {screen:?}: {a:?} and {b:?} overlap");
                }
            }
        }
    }
}

#[test]
fn nothing_on_a_page_is_drawn_over_anything_else_at_any_size() {
    nothing_overlaps(&with_target(player(true)));
}

#[test]
fn nothing_on_a_page_spills_out_of_its_card() {
    for state in [with_target(player(true)), admin_1999()] {
        for screen in [(1920.0, 1080.0), (800.0, 600.0)] {
            for (name, h) in every_page(&state, screen) {
                let admin = &h.ui.windows.admin;
                assert!(!admin.cards.is_empty(), "{name}");
                for card in &admin.cards {
                    assert!(
                        card.bottom() <= admin.replies_at.y,
                        "{name} at {screen:?}: {card:?} runs into the replies"
                    );
                }
                let shown = admin
                    .laid_out
                    .iter()
                    .chain(admin.offered.iter().map(|(_, r)| r));
                for r in shown {
                    assert!(
                        admin.cards.iter().any(|c| inside(*r, *c)),
                        "{name} at {screen:?}: {r:?} is outside every card {:?}",
                        admin.cards
                    );
                }
            }
        }
    }
}

#[test]
fn a_control_sends_its_line_on_the_player_s_behalf() {
    let state = player(true);
    let mut h = opened(&state, page::ME);
    let out = press(&mut h, &state, "@cloak on");
    assert_eq!(said(&out), ["@cloak on"]);
    assert!(!out.iter().any(|r| matches!(r, UiRequest::Appraise(_))));
}

#[test]
fn a_check_box_sends_the_other_state_and_shows_it() {
    let state = player(true);
    let mut h = opened(&state, page::ME);
    assert!(offered(&h).contains(&"@neversaydie on".to_owned()));
    assert_eq!(
        said(&press(&mut h, &state, "@neversaydie on")),
        ["@neversaydie on"]
    );
    let now = offered(&h);
    assert!(now.contains(&"@neversaydie off".to_owned()), "{now:?}");
    assert!(!now.contains(&"@neversaydie on".to_owned()), "{now:?}");
    assert_eq!(
        said(&press(&mut h, &state, "@neversaydie off")),
        ["@neversaydie off"]
    );
    assert_eq!(said(&press(&mut h, &state, "@god")), ["@god"]);
    assert_eq!(said(&press(&mut h, &state, "@ungod")), ["@ungod"]);
    // A server-side toggle sends the same both ways.
    assert_eq!(said(&press(&mut h, &state, "@mrt")), ["@mrt"]);
    assert_eq!(said(&press(&mut h, &state, "@mrt")), ["@mrt"]);
}

#[test]
fn radios_and_dropdowns_send_the_word_chosen() {
    let state = player(true);
    let mut h = opened(&state, page::ME);
    assert_eq!(said(&press(&mut h, &state, "@pk pkl")), ["@pk pkl"]);
    assert_eq!(
        said(&press(&mut h, &state, "@cloak creature")),
        ["@cloak creature"]
    );
    // The faction's dropdown opened and its second choice clicked.
    h.ui.windows.admin.set_field(field::FACTION_RANK, "3");
    h.frame(&state);
    let faction =
        h.ui.windows
            .admin
            .dropdowns
            .iter()
            .find(|(n, _)| n == "None")
            .expect("the faction")
            .1;
    click(&mut h, &state, faction);
    let second = Rect::new(
        faction.x,
        faction.bottom() + 2.0 + 3.0 + faction.h.max(24.0),
        faction.w,
        faction.h.max(24.0),
    );
    click(&mut h, &state, second);
    assert_eq!(h.ui.windows.admin.faction, 1);
    assert_eq!(
        said(&press(&mut h, &state, "@faction ch 3")),
        ["@faction ch 3"]
    );
}

#[test]
fn a_form_builds_what_the_server_reads() {
    let state = player(true);
    let mut h = opened(&state, page::PLAYERS);
    let admin = |h: &mut Harness, id, text: &str| h.ui.windows.admin.set_field(id, text);
    admin(&mut h, field::NAME, "Foo Bar");
    admin(&mut h, field::AMOUNT, "1000");
    h.ui.windows.admin.access = 2;
    h.frame(&state);
    for want in [
        "@teleto Foo Bar",
        "@buff Foo Bar 8",
        "@grantxp Foo Bar 1000",
        "@set-characteraccess \"Foo Bar\" Sentinel",
    ] {
        assert!(
            offered(&h).contains(&want.to_owned()),
            "{want}: {:?}",
            offered(&h)
        );
    }
    h.ui.windows.admin.give = 1;
    h.frame(&state);
    assert!(offered(&h).contains(&"@grantluminance Foo Bar 1000".to_owned()));
    h.ui.windows.admin.players_tab = 1;
    h.frame(&state);
    assert!(offered(&h).contains(&"@boot char Foo Bar".to_owned()));
    admin(&mut h, field::BOOT_REASON, "spam");
    admin(&mut h, field::ACCOUNT, "foo acct");
    admin(&mut h, field::HOURS, "2");
    admin(&mut h, field::BAN_REASON, "too much spam");
    admin(&mut h, field::NEW_NAME, "New Name");
    h.frame(&state);
    let offered = offered(&h);
    for want in [
        "@boot char Foo Bar, spam",
        "@ban \"foo acct\" 0 2 0 too much spam",
        "@unban \"foo acct\"",
        "@rename Foo Bar, New Name",
    ] {
        assert!(offered.contains(&want.to_owned()), "{want}: {offered:?}");
    }
}

#[test]
fn a_ban_with_no_length_is_not_offered() {
    let state = player(true);
    let mut h = opened(&state, page::PLAYERS);
    h.ui.windows.admin.players_tab = 1;
    h.ui.windows.admin.set_field(field::ACCOUNT, "acct");
    h.frame(&state);
    let banning = |h: &Harness| offered(h).iter().any(|l| l.starts_with("@ban "));
    assert!(!banning(&h));
    h.ui.windows.admin.set_field(field::DAYS, "x");
    h.frame(&state);
    assert!(!banning(&h));
    h.ui.windows.admin.set_field(field::DAYS, "1");
    h.frame(&state);
    assert!(banning(&h));
}

#[test]
fn a_dangerous_control_takes_a_second_press_and_forgets_the_first() {
    let state = player(true);
    let mut h = opened(&state, page::SERVER);
    // Logins Closed is a radio, and keeps the second press.
    let close = "@world close";
    assert!(said(&press(&mut h, &state, close)).is_empty(), "armed");
    assert_eq!(said(&press(&mut h, &state, close)), [close]);

    // Five seconds on, the first press has lapsed.
    assert!(said(&press(&mut h, &state, close)).is_empty(), "armed");
    for _ in 0..300 {
        h.frame(&state);
    }
    assert!(said(&press(&mut h, &state, close)).is_empty(), "armed anew");

    // A button does the same.
    let boot = "@world close boot";
    assert!(said(&press(&mut h, &state, boot)).is_empty(), "armed");
    assert_eq!(said(&press(&mut h, &state, boot)), [boot]);
}

#[test]
fn a_shutdown_always_sets_its_delay_first() {
    let state = player(true);
    let mut h = opened(&state, page::SERVER);
    h.ui.windows
        .admin
        .set_field(field::SHUTDOWN_MESSAGE, "Back soon");
    let both = "@set-shutdown-interval 300\n@shutdown Back soon";
    assert!(said(&press(&mut h, &state, both)).is_empty(), "armed");
    assert_eq!(
        said(&press(&mut h, &state, both)),
        ["@set-shutdown-interval 300", "@shutdown Back soon"]
    );
}

#[test]
fn weather_and_light_everywhere_takes_a_second_press() {
    let state = player(true);
    let mut h = opened(&state, page::SERVER);
    h.ui.windows.admin.set_field(field::ENVIRONMENT, "fog");
    assert_eq!(
        said(&press(&mut h, &state, "@setlbenviron fog")),
        ["@setlbenviron fog"]
    );
    h.ui.windows.admin.everywhere = true;
    let all = "@setglobalenviron fog";
    assert!(said(&press(&mut h, &state, all)).is_empty(), "armed");
    assert_eq!(said(&press(&mut h, &state, all)), [all]);
}

#[test]
fn a_command_on_the_selection_has_it_appraised_afresh_first() {
    let state = with_target(player(true));
    let mut h = opened(&state, page::SELECTION);
    press(&mut h, &state, "@delete");
    let out = press(&mut h, &state, "@delete");
    let at = |want: &UiRequest| out.iter().position(|r| r == want).expect("sent");
    let cancel = at(&UiRequest::CancelAppraisal);
    let appraise = at(&UiRequest::Appraise(ObjectId(0x8000_1A2C)));
    let delete = at(&UiRequest::ChatLineOnBehalf {
        text: "@delete".into(),
        window: 0,
    });
    assert!(cancel < appraise && appraise < delete, "{out:?}");
    // A report row on it does the same.
    let out = press(&mut h, &state, "@getinfo");
    assert_eq!(said(&out), ["@getinfo"]);
    assert!(out.contains(&UiRequest::Appraise(ObjectId(0x8000_1A2C))));
}

#[test]
fn with_nothing_selected_the_selection_page_offers_nothing_that_needs_it() {
    let state = player(true);
    let h = opened(&state, page::SELECTION);
    assert!(
        selection_lines(&h).is_empty(),
        "{:?}",
        h.ui.windows.admin.offered
    );
}

/// The offered lines that act on the selection.
fn selection_lines(h: &Harness) -> Vec<String> {
    offered(h)
        .into_iter()
        .filter(|l| {
            l.strip_prefix('@')
                .and_then(|l| l.split(' ').next())
                .is_some_and(pyreal_client_model::cmd::admin::admin_needs_selection)
        })
        .collect()
}

#[test]
fn every_command_can_be_found_and_one_that_needs_a_selection_waits_for_it() {
    let state = player(true);
    let mut h = opened(&state, page::COMMANDS);
    h.ui.windows
        .admin
        .set_field(field::SEARCH, "the selected object");
    h.frame(&state);
    let delete = row(&h, "@delete");
    click(&mut h, &state, delete);
    assert!(
        !offered(&h).contains(&"@delete".to_owned()),
        "no selection, no bare command: {:?}",
        h.ui.windows.admin.offered
    );
    let with = with_target(state);
    h.frame(&with);
    assert_eq!(
        offered(&h).iter().filter(|l| *l == "@delete").count(),
        1,
        "with a selection it can run"
    );
}

#[test]
fn the_replies_show_a_reply_but_not_a_line_long_after() {
    let mut state = player(true);
    let mut h = opened(&state, page::ME);
    press(&mut h, &state, "@god");
    state.new_chat = vec![line("You are now a god.")];
    h.frame(&state);
    state.new_chat = vec![];
    assert_eq!(h.ui.windows.admin.replies(), ["You are now a god."]);
    for _ in 0..240 {
        h.frame(&state);
    }
    state.new_chat = vec![line("Much later.")];
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.replies(), ["You are now a god."]);
}

#[test]
fn someone_talking_is_not_a_reply() {
    let mut state = player(true);
    let mut h = opened(&state, page::ME);
    press(&mut h, &state, "@god");
    state.new_chat = vec![ChatLine {
        chat_type: 2,
        text: "Bob says, \"hello\"".into(),
        window: 0,
    }];
    h.frame(&state);
    assert!(h.ui.windows.admin.replies().is_empty());
}

#[test]
fn the_online_list_comes_from_the_server_s_answer() {
    let mut state = player(true);
    let mut h = opened(&state, page::PLAYERS);
    h.frame(&state);
    state.new_chat = vec![line(
        "Foo Bar : 12\n+Admin : 3\nTotal connected Players: 2\n",
    )];
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.online(), ["Foo Bar", "+Admin"]);
    state.new_chat = vec![];
    h.frame(&state);
    let foo = row(&h, "Foo Bar");
    click(&mut h, &state, foo);
    assert_eq!(h.ui.windows.admin.field(field::NAME), "Foo Bar");
}

#[test]
fn asking_for_where_the_player_is_fills_travel_s_search_and_goes_there() {
    let mut state = player(true);
    let mut h = opened(&state, page::TRAVEL);
    assert_eq!(said(&press(&mut h, &state, "@loc")), ["@loc"]);
    state.new_chat = vec![line(
        "Your location is: 0x7F0401AD [12.3 -28.4 0.0] 1 0 0 0",
    )];
    h.frame(&state);
    state.new_chat = vec![];
    assert_eq!(
        h.ui.windows.admin.field(field::PLACE),
        "0x7F0401AD [12.3 -28.4 0.0] 1 0 0 0"
    );
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.spots(), [Spot::Location]);
    let out = press(
        &mut h,
        &state,
        "@teleloc 0x7F0401AD [12.3 -28.4 0.0] 1 0 0 0",
    );
    assert_eq!(said(&out).len(), 1);
}

/// The names of Travel's rows this frame, in order.
fn travel_rows(h: &Harness) -> Vec<String> {
    h.ui.windows
        .admin
        .rows
        .iter()
        .map(|(n, _)| n.clone())
        .collect()
}

#[test]
fn travel_s_search_matches_part_of_a_name_and_ranks_as_spawn_s_does_per_kind() {
    let state = player(true);
    let mut h = opened(&state, page::TRAVEL);
    h.ui.windows.admin.set_field(field::PLACE, "holt");
    h.frame(&state);
    let rows = travel_rows(&h);
    assert_eq!(rows[0], "Holtburg", "the name itself first: {rows:?}");
    assert!(rows.contains(&"Holtburg Dungeon".to_owned()), "{rows:?}");
    // The server's two at the end.
    let spots = h.ui.windows.admin.spots();
    assert_eq!(
        &spots[spots.len() - 2..],
        [Spot::PointOfInterest, Spot::Dungeon]
    );

    h.ui.windows.admin.place_filter = PlaceFilter::Dungeons;
    h.frame(&state);
    let rows = travel_rows(&h);
    assert!(!rows.contains(&"Holtburg".to_owned()), "{rows:?}");
    assert!(rows.contains(&"Holtburg Dungeon".to_owned()), "{rows:?}");
    assert!(rows.contains(&"Holtburg Redoubt".to_owned()), "{rows:?}");

    h.ui.windows.admin.place_filter = PlaceFilter::Towns;
    h.frame(&state);
    assert_eq!(travel_rows(&h)[0], "Holtburg");
    assert!(!travel_rows(&h).contains(&"Holtburg Dungeon".to_owned()));

    // With nothing typed, a kind lists every place of it by name.
    h.ui.windows.admin.set_field(field::PLACE, "");
    h.ui.windows.admin.place_filter = PlaceFilter::Towns;
    h.frame(&state);
    let towns = h.ui.windows.admin.spots().len();
    assert!(towns > 20, "{towns} towns");
    let rows = travel_rows(&h);
    let mut sorted = rows.clone();
    sorted.sort();
    assert_eq!(rows, sorted, "by name");
    h.ui.windows.admin.place_filter = PlaceFilter::All;
    h.frame(&state);
    assert!(
        h.ui.windows.admin.spots().is_empty(),
        "all of them waits for a name"
    );
}

/// Whether `line` is `@tele` with map coordinates as the map's teleport words them.
fn is_map_tele(line: &str) -> bool {
    let Some(place) = line.strip_prefix("@tele ") else {
        return false;
    };
    let Some((ns, ew)) = place.split_once(',') else {
        return false;
    };
    let number =
        |s: &str, ends: [char; 2]| s.ends_with(ends) && s[..s.len() - 1].parse::<f64>().is_ok();
    number(ns, ['n', 's']) && number(ew, ['e', 'w'])
}

/// Whether `line` is one of Travel's teleports: `@tele` with map coordinates, or `@teleloc`.
fn is_travel(line: &str) -> bool {
    is_map_tele(line) || line.starts_with("@teleloc 0x")
}

#[test]
fn picking_a_place_and_going_there_sends_its_teleport() {
    let state = player(true);
    let mut h = opened(&state, page::TRAVEL);
    h.ui.windows.admin.set_field(field::PLACE, "holtburg");
    h.frame(&state);
    assert!(matches!(h.ui.windows.admin.spot, Some(Spot::Place(_))));
    let go = offered(&h)
        .into_iter()
        .find(|l| l.starts_with("@tele "))
        .expect("Go There");
    assert!(is_map_tele(&go), "{go}");
    assert_eq!(said(&press(&mut h, &state, &go)), [go.as_str()]);

    // A click picks another; Go There goes there.
    let dungeon = row(&h, "Holtburg Dungeon");
    assert!(
        said(&click(&mut h, &state, dungeon)).is_empty(),
        "a click only picks"
    );
    let there = offered(&h)
        .into_iter()
        .find(|l| is_travel(l))
        .expect("Go There");
    assert_ne!(there, go);
    assert!(
        there.starts_with("@teleloc 0x01F6"),
        "into the dungeon: {there}"
    );

    // A double-click goes at once.
    h.ui.windows.admin.spot = None;
    h.frame(&state);
    let town = row(&h, "Holtburg");
    h.move_to(town.x + town.w / 2.0, town.y + town.h / 2.0);
    h.input.double = true;
    h.press();
    let out = h.frame(&state).requests;
    h.release();
    h.input.double = false;
    h.frame(&state);
    assert_eq!(said(&out), [go.as_str()], "double-click");
}

#[test]
fn travel_s_search_box_takes_the_keyboard_up_down_and_enter_go_and_escape_clears() {
    let state = player(true);
    let mut h = opened(&state, page::TRAVEL);
    h.ui.windows.admin.set_field(field::PLACE, "holtburg");
    h.frame(&state);
    let search =
        h.ui.windows
            .admin
            .boxes
            .iter()
            .find(|(id, _)| *id == field::PLACE)
            .expect("the search")
            .1;
    click(
        &mut h,
        &state,
        Rect::new(search.x, search.y, search.w / 2.0, search.h),
    );
    assert_eq!(h.ui.windows.text_focus_mark().0, field::PLACE);
    let first = h.ui.windows.admin.spot;
    h.input.keys = vec![vk::DOWN];
    h.frame(&state);
    h.input.keys.clear();
    let second = h.ui.windows.admin.spot;
    assert_ne!(first, second, "Down moves the pick");
    assert_eq!(second, h.ui.windows.admin.spots().get(1).copied());
    h.input.keys = vec![vk::UP];
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.spot, first, "Up moves it back");
    h.input.keys = vec![vk::ENTER];
    let out = h.frame(&state).requests;
    h.input.keys.clear();
    let sent = said(&out);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(is_map_tele(sent[0]), "Enter goes: {sent:?}");
    h.input.keys = vec![vk::ESCAPE];
    h.frame(&state);
    h.input.keys.clear();
    assert_eq!(h.ui.windows.admin.field(field::PLACE), "", "Escape clears");
    assert!(
        h.ui.windows.is_open(WindowId::Admin),
        "and keeps the window"
    );
}

#[test]
fn typed_coordinates_a_location_and_the_server_s_rows_send_their_commands() {
    let state = player(true);
    let mut h = opened(&state, page::TRAVEL);
    h.ui.windows.admin.set_field(field::PLACE, "37.3s 67w");
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.spots(), [Spot::Coordinates]);
    assert_eq!(
        said(&press(&mut h, &state, "@tele 37.3s 67w")),
        ["@tele 37.3s 67w"]
    );

    h.ui.windows
        .admin
        .set_field(field::PLACE, "0x7F0401AD [12.3 -28.4 0.0]");
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.spots(), [Spot::Location]);
    let loc = "@teleloc 0x7F0401AD [12.3 -28.4 0.0]";
    assert_eq!(said(&press(&mut h, &state, loc)), [loc]);

    h.ui.windows.admin.set_field(field::PLACE, "Mount Esper");
    h.frame(&state);
    let poi = row(&h, "Point of interest \"Mount Esper\"");
    click(&mut h, &state, poi);
    assert_eq!(
        said(&press(&mut h, &state, "@telepoi Mount Esper")),
        ["@telepoi Mount Esper"]
    );
    let dungeon = row(&h, "Dungeon \"Mount Esper\"");
    click(&mut h, &state, dungeon);
    assert_eq!(
        said(&press(&mut h, &state, "@teledungeon Mount Esper")),
        ["@teledungeon Mount Esper"]
    );
    assert_eq!(
        said(&press(&mut h, &state, "@telepoi list")),
        ["@telepoi list"]
    );
}

#[test]
fn travel_searches_the_era_s_own_places() {
    // Atqur is a vendor on the launch map alone.
    for (era, found) in [(EraId::Launch, true), (EraId::Eor, false)] {
        let state = GameState {
            era_id: era,
            ..player(true)
        };
        let mut h = opened(&state, page::TRAVEL);
        h.ui.windows.admin.set_field(field::PLACE, "atqur");
        h.frame(&state);
        assert_eq!(
            travel_rows(&h).contains(&"Atqur".to_owned()),
            found,
            "{era:?}: {:?}",
            travel_rows(&h)
        );
    }
}

/// The map window open, drawn once, and the point in the middle of its picture.
fn map_open(state: &GameState) -> (Harness, (f32, f32)) {
    let mut h = Harness::with_built_in_art();
    h.frame(state);
    h.ui.windows.open(WindowId::Map, 0.0);
    h.frame(state);
    let r = h.ui.windows.map_picture.expect("the map's picture");
    (h, (r.x + r.w / 2.0, r.y + r.h / 2.0))
}

fn click_at(h: &mut Harness, state: &GameState, at: (f32, f32)) -> Vec<UiRequest> {
    h.move_to(at.0, at.1);
    h.frame(state);
    h.press();
    let mut out = h.frame(state).requests;
    h.release();
    out.extend(h.frame(state).requests);
    out
}

#[test]
fn a_player_s_map_has_no_teleport_and_a_press_on_it_sends_nothing() {
    let state = player(false);
    let (mut h, middle) = map_open(&state);
    assert_eq!(h.ui.windows.admin.map_button, None);
    assert!(said(&click_at(&mut h, &state, middle)).is_empty());
}

/// The press itself is the map test's: here the built-in art has no ground data, so the armed
/// press sends nothing.
#[test]
fn an_administrator_s_map_teleport_waits_for_its_button() {
    let state = player(true);
    let (mut h, middle) = map_open(&state);
    assert!(
        said(&click_at(&mut h, &state, middle)).is_empty(),
        "not armed"
    );

    let b = h.ui.windows.admin.map_button.expect("the button");
    click_at(&mut h, &state, (b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(h.ui.windows.admin.map_armed);
    assert!(
        said(&click_at(&mut h, &state, middle)).is_empty(),
        "no ground data here"
    );
    assert!(h.ui.windows.admin.map_armed, "still armed");
}

/// The map open with its Teleport button pressed.
fn armed(state: &GameState) -> (Harness, (f32, f32)) {
    let (mut h, middle) = map_open(state);
    let b = h.ui.windows.admin.map_button.expect("the button");
    click_at(&mut h, state, (b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(h.ui.windows.admin.map_armed);
    (h, middle)
}

/// The pointer on the world over `place`, and what the buttons did there.
fn on_world(
    state: &GameState,
    place: Option<(f64, f64)>,
    clicked: bool,
    cancelled: bool,
) -> GameState {
    let mut s = state.clone();
    s.world_aim = Some(WorldAim {
        place,
        clicked,
        cancelled,
    });
    s
}

#[test]
fn closing_the_map_keeps_its_teleport_for_the_world_and_escape_lets_it_go() {
    let state = player(true);
    let (mut h, _) = armed(&state);
    h.ui.windows.close(WindowId::Map);
    h.frame(&state);
    assert!(h.ui.windows.admin.map_armed, "still aimed over the world");
    h.input.keys = vec![vk::ESCAPE];
    h.frame(&state);
    assert!(!h.ui.windows.admin.map_armed);
}

#[test]
fn escape_lets_go_of_the_teleport_before_it_closes_the_map() {
    let state = player(true);
    let (mut h, _) = armed(&state);
    h.input.keys = vec![vk::ESCAPE];
    h.frame(&state);
    assert!(!h.ui.windows.admin.map_armed);
    assert!(h.ui.windows.is_open(WindowId::Map));
}

#[test]
fn a_click_on_the_world_teleports_there_exactly_once() {
    let state = player(true);
    let (mut h, _) = armed(&state);
    let over = on_world(&state, Some((-37.3124, 67.0406)), false, false);
    assert!(
        said(&h.frame(&over).requests).is_empty(),
        "aimed, not clicked"
    );
    assert!(h.ui.windows.admin.map_armed);
    let tip =
        h.ui.windows
            .tip()
            .expect("the place is named by the pointer");
    assert_eq!(tip.1[0], "37.3S, 67.0E");

    let clicked = on_world(&state, Some((-37.3124, 67.0406)), true, false);
    assert_eq!(said(&h.frame(&clicked).requests), ["@tele 37.312s,67.041e"]);
    assert!(!h.ui.windows.admin.map_armed, "one click, one teleport");
    assert!(said(&h.frame(&clicked).requests).is_empty());
}

#[test]
fn a_click_on_the_sky_goes_nowhere_and_a_right_click_lets_go() {
    let state = player(true);
    let (mut h, _) = armed(&state);
    assert!(said(&h.frame(&on_world(&state, None, true, false)).requests).is_empty());
    assert!(h.ui.windows.admin.map_armed, "still aimed");
    let away = on_world(&state, Some((1.0, 2.0)), false, true);
    assert!(said(&h.frame(&away).requests).is_empty());
    assert!(!h.ui.windows.admin.map_armed);
}

#[test]
fn a_click_on_the_world_does_nothing_unarmed_or_for_a_player() {
    for state in [player(true), player(false)] {
        let (mut h, _) = map_open(&state);
        let clicked = on_world(&state, Some((10.0, 10.0)), true, false);
        assert!(said(&h.frame(&clicked).requests).is_empty());
    }
}

fn with_weenies(mut state: GameState) -> GameState {
    let list = pyreal_client_model::cmd::weenies::WeenieList::parse(
        "dereth-weenie-list\t1\nworld\tLocal\n\
         weenie\t7\tdrudgeskulker\t10\t16\t3\t8\t-\tDrudge Skulker\n\
         weenie\t351\tswordlong\t6\t1\t-\t-\t-\tLong Sword\n",
    )
    .expect("a list");
    state.weenies = Some(pyreal_client_runtime::weenie_list::WeenieListState::Ready(
        std::sync::Arc::new(list),
    ));
    state
}

#[test]
fn spawn_makes_what_is_picked_by_its_id_a_creature_beside_and_an_item_in_the_pack() {
    let state = with_weenies(player(true));
    let mut h = opened(&state, page::SPAWN);
    assert!(h.ui.windows.admin_wants_weenies(), "it asks for the list");
    h.ui.windows.admin.set_field(field::FIND, "drudge");
    h.ui.windows
        .admin
        .set_only(pyreal_client_model::cmd::weenies::Only::Creatures);
    h.frame(&state);
    assert_eq!(
        h.ui.windows.admin.picked,
        Some(Found::Weenie(7)),
        "the first found is picked"
    );
    let out = press(&mut h, &state, "@create 7");
    assert_eq!(said(&out), ["@create 7"]);
    h.ui.windows.admin.set_field(field::FIND, "long sw");
    h.ui.windows
        .admin
        .set_only(pyreal_client_model::cmd::weenies::Only::Items);
    h.ui.windows.admin.set_field(field::FIND_AMOUNT, "3");
    h.frame(&state);
    let out = press(&mut h, &state, "@ci 351 3");
    assert_eq!(said(&out), ["@ci 351 3"]);
    assert!(
        offered(&h).contains(&"@create 351 3".to_owned()),
        "an item can be dropped beside them too"
    );
    h.ui.windows.admin.set_field(field::PALETTE, "12");
    h.frame(&state);
    assert!(
        offered(&h).contains(&"@create 351 3 12".to_owned()),
        "{:?}",
        offered(&h)
    );
    h.ui.windows.admin.set_field(field::PALETTE, "");
    h.ui.windows.admin.set_field(field::FIND_NAME, "Blade");
    h.frame(&state);
    let out = press(&mut h, &state, "@createnamed 351 3 Blade");
    assert_eq!(said(&out), ["@createnamed 351 3 Blade"]);
    // What was made is offered again under Recent.
    h.frame(&state);
    assert!(h.ui.windows.admin.laid_out.len() > 10);
}

#[test]
fn spawn_s_search_box_moves_the_pick_with_up_and_down_and_makes_it_with_enter() {
    let state = with_weenies(player(true));
    let mut h = opened(&state, page::SPAWN);
    h.ui.windows.admin.set_field(field::FIND, "d");
    h.frame(&state);
    let search =
        h.ui.windows
            .admin
            .boxes
            .iter()
            .find(|(id, _)| *id == field::FIND)
            .expect("the search")
            .1;
    click(
        &mut h,
        &state,
        Rect::new(search.x, search.y, search.w / 2.0, search.h),
    );
    assert_eq!(h.ui.windows.text_focus_mark().0, field::FIND);
    h.ui.windows.admin.set_field(field::FIND, "drudge");
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.picked, Some(Found::Weenie(7)));
    h.input.keys = vec![vk::ENTER];
    let out = h.frame(&state).requests;
    h.input.keys.clear();
    assert_eq!(said(&out), ["@create 7"], "Enter makes the pick");
}

#[test]
fn spawn_makes_what_is_typed_when_the_world_has_no_list() {
    let mut state = player(true);
    state.weenies = Some(pyreal_client_runtime::weenie_list::WeenieListState::Failed(
        "This server does not provide a list of objects available to spawn.".to_owned(),
    ));
    let mut h = opened(&state, page::SPAWN);
    h.ui.windows.admin.set_field(field::FIND, "drudgeskulker");
    h.frame(&state);
    assert_eq!(h.ui.windows.admin.picked, Some(Found::Typed));
    for want in ["@create drudgeskulker", "@ci drudgeskulker"] {
        assert!(
            offered(&h).contains(&want.to_owned()),
            "{want}: {:?}",
            offered(&h)
        );
    }
    h.ui.windows.admin.set_field(field::FIND_AMOUNT, "2");
    h.ui.windows.admin.set_field(field::PALETTE, "4");
    h.ui.windows.admin.set_field(field::SHADE, "0.5");
    h.frame(&state);
    assert!(offered(&h).contains(&"@create drudgeskulker 2 4 0.5".to_owned()));
    h.ui.windows.admin.tab = page::PLAYERS;
    h.frame(&state);
    assert!(!h.ui.windows.admin_wants_weenies(), "only Spawn asks");
}

fn with_drudges(mut state: GameState, n: u32) -> GameState {
    let mut text = "dereth-weenie-list\t1\nworld\tLocal\n".to_owned();
    for i in 0..n {
        text += &format!(
            "weenie\t{}\tdrudge{i}\t10\t16\t3\t8\t-\tDrudge {i}\n",
            1000 + i
        );
    }
    let list = pyreal_client_model::cmd::weenies::WeenieList::parse(&text).expect("a list");
    state.weenies = Some(pyreal_client_runtime::weenie_list::WeenieListState::Ready(
        std::sync::Arc::new(list),
    ));
    state
}

#[test]
fn a_search_s_results_stay_where_the_wheel_leaves_them_until_the_query_changes() {
    let state = with_drudges(player(true), 60);
    let mut h = opened(&state, page::SPAWN);
    h.ui.windows.admin.set_field(field::FIND, "drudge");
    h.ui.windows
        .admin
        .set_only(pyreal_client_model::cmd::weenies::Only::Creatures);
    h.frame(&state);
    let list =
        h.ui.windows
            .admin
            .laid_out
            .iter()
            .copied()
            .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
            .expect("the results");
    h.move_to(list.x + list.w / 2.0, list.y + list.h / 2.0);
    for _ in 0..3 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    let scrolled = h.ui.windows.admin.found_scroll;
    assert!(scrolled > 0.0, "the wheel scrolls the results");
    for _ in 0..10 {
        h.frame(&state);
    }
    assert_eq!(h.ui.windows.admin.found_scroll, scrolled, "and they stay");

    for _ in 0..20 {
        h.input.wheel = -1.0;
        h.frame(&state);
    }
    let bottom = h.ui.windows.admin.found_scroll;
    let fewer = with_drudges(player(true), 20);
    h.frame(&fewer);
    h.frame(&fewer);
    let held = h.ui.windows.admin.found_scroll;
    assert!(
        held > 0.0 && held < bottom,
        "a shorter list for the same query keeps the place as far as it reaches: {held} of {bottom}"
    );

    h.ui.windows.admin.set_field(field::FIND, "drudge 1");
    h.frame(&fewer);
    assert_eq!(
        h.ui.windows.admin.found_scroll, 0.0,
        "a new query starts at the top"
    );
}

fn admin_1999() -> GameState {
    GameState {
        wire_1999: true,
        ..with_target(player(true))
    }
}

/// On a world speaking the 1999 protocol, every control sends a command its server has, in the
/// server's own form, and one the server has nothing for is left out.
#[test]
fn on_a_1999_world_every_control_has_the_servers_form_and_the_rest_are_left_out() {
    use pyreal_client_model::cmd::admin_1999::{admin_on_1999, lines_on_1999, On1999};
    let state = admin_1999();
    let mut seen = Vec::new();
    for tab in 0..PAGES.len() {
        let mut h = opened(&state, tab);
        for id in [
            field::NAME,
            field::FIND,
            field::FIND_AMOUNT,
            field::MESSAGE,
            field::EVENT,
        ] {
            h.ui.windows.admin.set_field(id, "1");
        }
        h.ui.windows.admin.set_field(field::PLACE, "37.3s 67w");
        h.frame(&state);
        for line in offered(&h) {
            assert_ne!(admin_on_1999(&line), On1999::Missing, "{line} is offered");
            seen.extend(lines_on_1999(&line));
        }
    }
    for wanted in [
        "@teletome 1",
        "@teleto 37.3S 67W",
        "@godly",
        "@invis on",
        "@spawnwcid 1 1 2",
        "@spawnwcidinv 1",
        "@global 1",
        "@removethis",
        "@getinfo",
        "@explorehelp",
    ] {
        assert!(
            seen.iter().any(|l| l == wanted),
            "{wanted} not offered: {seen:?}"
        );
    }
    for gone in [
        "@boot",
        "@ban",
        "@buff",
        "@home",
        "@telepoi",
        "@listplayers",
        "@heal",
    ] {
        assert!(
            !seen.iter().any(|l| l.starts_with(gone)),
            "{gone} is offered: {seen:?}"
        );
    }
}

/// A 1999 world takes the map's `@teleloc` as it is (the AC1999 server reads the same form), so
/// without the ground's data its press sends nothing either.
#[test]
fn on_a_1999_world_the_map_teleport_needs_the_ground_too() {
    let state = admin_1999();
    let (mut h, middle) = map_open(&state);
    let b = h.ui.windows.admin.map_button.expect("the button");
    click_at(&mut h, &state, (b.x + b.w / 2.0, b.y + b.h / 2.0));
    assert!(said(&click_at(&mut h, &state, middle)).is_empty());
    assert!(h.ui.windows.admin.map_armed, "still armed");
}

#[test]
fn on_a_1999_world_a_click_on_the_world_goes_by_coordinates() {
    let state = admin_1999();
    let (mut h, _) = armed(&state);
    let clicked = on_world(&state, Some((12.5, -40.25)), true, false);
    assert_eq!(
        said(&h.frame(&clicked).requests),
        ["@teleto 12.500N 40.250W"]
    );
}

#[test]
fn on_a_1999_world_a_players_name_goes_as_one_argument() {
    let state = admin_1999();
    let mut h = opened(&state, page::PLAYERS);
    h.ui.windows.admin.set_field(field::NAME, "Baron Lark");
    let out = press(&mut h, &state, "@teleto Baron Lark");
    assert_eq!(said(&out), ["@tele \"Baron Lark\""]);
}

#[test]
fn on_a_1999_world_nothing_on_a_page_is_drawn_over_anything_else() {
    nothing_overlaps(&admin_1999());
}

/// An instrument: each page of the window, Travel's search with what it found and with
/// coordinates typed, and Players on both its tabs, into `<PYREAL_UI_SHOTS>/admin-*.png`.
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_the_admin_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let mut state = with_weenies(with_target(player(true)));
    state.connected = true;
    if let Some(t) = &mut state.target {
        t.level = Some(8);
    }
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    h.ui.windows.open(WindowId::Admin, 0.0);
    h.ui.windows.admin.tab = page::PLAYERS;
    h.frame(&state);
    let mut heard = state.clone();
    heard.new_chat = vec![
        line("Alpha : 1"),
        line("Bravo : 2"),
        line("Tester : 3"),
        line("Zephyr : 4"),
        line("Total connected Players: 4"),
    ];
    h.frame(&heard);
    h.ui.windows.admin.set_field(field::NAME, "Tester");
    // Two things made, for Spawn's Recent.
    h.ui.windows.admin.tab = page::SPAWN;
    h.frame(&state);
    let search = h.ui.windows.admin.boxes[0].1;
    click(
        &mut h,
        &state,
        Rect::new(search.x, search.y, search.w / 2.0, search.h),
    );
    for find in ["long sword", "drudge"] {
        h.ui.windows.admin.set_field(field::FIND, find);
        h.frame(&state);
        h.input.keys = vec![vk::ENTER];
        h.frame(&state);
        h.input.keys.clear();
    }
    h.ui.windows.close(WindowId::Admin);
    h.frame(&state);
    h.ui.windows.open(WindowId::Admin, 0.0);
    let art = h.ui.art.clone();
    let ((w, wh), (x, y)) = WindowId::Admin.geometry();
    let part = Rect::new(x - 20.0, y - 40.0, w + 40.0, wh + 60.0);
    // Each picture: its name, the page, Players' inner tab, Spawn's search and Travel's.
    let shots: [(&str, usize, usize, &str, &str); 11] = [
        ("1-spawn", page::SPAWN, 0, "drudge", ""),
        ("2-travel", page::TRAVEL, 0, "", "holt"),
        ("3-travel-coordinates", page::TRAVEL, 0, "", "37.3s 67w"),
        ("4-me", page::ME, 0, "", ""),
        ("5-selection", page::SELECTION, 0, "", ""),
        ("6-players-help", page::PLAYERS, 0, "", ""),
        ("7-players-moderate", page::PLAYERS, 1, "", ""),
        ("8-server", page::SERVER, 0, "", ""),
        ("9-commands", page::COMMANDS, 0, "", ""),
        ("10-spawn-empty", page::SPAWN, 0, "", ""),
        ("11-travel-towns", page::TRAVEL, 0, "", ""),
    ];
    for (name, tab, inner, find, place) in shots {
        h.ui.windows.admin.tab = tab;
        h.ui.windows.admin.players_tab = inner;
        h.ui.windows.admin.set_field(field::FIND, find);
        h.ui.windows.admin.set_field(field::PLACE, place);
        h.ui.windows.admin.place_filter = if name == "11-travel-towns" {
            PlaceFilter::Towns
        } else {
            PlaceFilter::All
        };
        h.frame(&state);
        if tab == page::COMMANDS {
            h.ui.windows.admin.set_field(field::SEARCH, "tele");
            h.frame(&state);
            let poi = row(&h, "@telepoi");
            click(&mut h, &state, poi);
            h.move_to(0.0, 0.0);
        }
        h.frame(&state);
        crate::ui_shots::write_part(&dir.join(format!("admin-{name}.png")), &h, &art, Some(part));
    }
}
