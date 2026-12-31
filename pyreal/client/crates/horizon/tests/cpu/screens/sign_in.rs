//! The world list's sign-in with several accounts kept for one world: the Account box a dropdown
//! of them, a pick signing in as that account with its kept password, the arrow keys, Enter and
//! Escape working the list while typing still edits the box, a press off the list closing it, a
//! row's minus asking before it takes the account off, and no list for a world with no account
//! kept.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::front_door::{
    DatsView, FrontDoorRequest, FrontDoorView, KeptAccount, WorldRow,
};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::worlds;

use crate::windows as panels;
use crate::Harness;
use panels::common::breaks_text_rules;

pub(crate) fn kept(name: &str, password_saved: bool) -> KeptAccount {
    KeptAccount {
        name: name.into(),
        password_saved,
    }
}

pub(crate) fn view(accounts: Vec<KeptAccount>) -> FrontDoorView {
    FrontDoorView {
        worlds: vec![WorldRow {
            slug: "local".into(),
            name: "Local".into(),
            host: "127.0.0.1".into(),
            port: 9000,
            account: Some("admin".into()),
            password_saved: accounts
                .iter()
                .any(|a| a.name == "admin" && a.password_saved),
            accounts,
        }],
        last_world: Some("local".into()),
        dats: DatsView {
            folder: Some("/dats".into()),
            ready: true,
            ..DatsView::default()
        },
        ..FrontDoorView::default()
    }
}

fn at_world_list(v: FrontDoorView) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.front_door = Some(v);
    h.frame(&GameState::default());
    h.frame(&GameState::default());
    h
}

pub(crate) fn control(h: &Harness, name: &str) -> Option<Rect> {
    h.ui.worlds
        .sign_in_drawn
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| *r)
}

fn click(h: &mut Harness, at: Rect) -> Vec<FrontDoorRequest> {
    let state = GameState::default();
    h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
    h.frame(&state);
    h.press();
    h.frame(&state);
    h.release();
    h.frame(&state);
    h.frame(&state);
    std::mem::take(&mut h.ui.front_door_requests)
}

fn signed_in_as(asked: &[FrontDoorRequest]) -> (String, String, bool) {
    let [FrontDoorRequest::SignIn {
        account,
        password,
        remember,
        ..
    }] = asked
    else {
        panic!("{asked:?}");
    };
    (account.clone(), password.clone(), *remember)
}

#[test]
fn each_kept_account_is_offered_in_the_account_dropdown_and_signs_in_with_its_password() {
    // admin's password is not kept, so Remember starts unticked and only alt's pick ticks it.
    let mut h = at_world_list(view(vec![
        kept("admin", false),
        kept("alt", true),
        kept("wren", false),
    ]));
    let open = control(&h, worlds::KEPT_ACCOUNTS).expect("the list's arrow");
    let account = control(&h, "Account").unwrap();
    assert!(
        (open.right() - account.right()).abs() < 0.01
            && (open.y - account.y).abs() < 0.01
            && (open.h - account.h).abs() < 0.01,
        "the arrow is the Account box's own right end"
    );
    assert!(click(&mut h, open).is_empty());
    let alt = control(&h, "account alt").expect("alt's row");
    let password = control(&h, "Password").unwrap();
    assert!(
        control(&h, "account admin").is_some() && control(&h, "account wren").is_some(),
        "{:?}",
        h.ui.worlds.sign_in_drawn.controls
    );
    assert!(
        alt.y < password.bottom() && alt.bottom() > password.y,
        "alt's row lies over the password box, which the test means to check is not pressed"
    );
    assert!(
        click(&mut h, alt).is_empty(),
        "a pick asks nothing of the host"
    );
    assert!(
        control(&h, "account alt").is_none(),
        "the list closes on a pick"
    );
    let log_in = control(&h, "Log In").unwrap();
    let asked = click(&mut h, log_in);
    assert_eq!(
        signed_in_as(&asked),
        ("alt".into(), String::new(), true),
        "the host reads alt's kept password"
    );
}

#[test]
fn a_press_off_the_open_list_closes_it_and_does_nothing_else() {
    let mut h = at_world_list(view(vec![kept("admin", true), kept("alt", true)]));
    let open = control(&h, worlds::KEPT_ACCOUNTS).unwrap();
    click(&mut h, open);
    assert!(control(&h, "account alt").is_some());
    let log_in = control(&h, "Log In").unwrap();
    assert!(
        click(&mut h, log_in).is_empty(),
        "the press closes the list, not a sign-in"
    );
    assert!(control(&h, "account alt").is_none());
    assert_eq!(signed_in_as(&click(&mut h, log_in)).0, "admin");
}

#[test]
fn a_world_with_no_kept_account_has_no_list() {
    let h = at_world_list(view(Vec::new()));
    assert!(control(&h, "Account").is_some());
    assert!(control(&h, worlds::KEPT_ACCOUNTS).is_none());
    let h = at_world_list(view(vec![kept("admin", true)]));
    assert!(
        control(&h, worlds::KEPT_ACCOUNTS).is_some(),
        "one kept account has its list, to remove it from"
    );
}

fn key(h: &mut Harness, vk: usize) -> Vec<FrontDoorRequest> {
    h.input.keys.push(vk);
    h.frame(&GameState::default());
    h.frame(&GameState::default());
    std::mem::take(&mut h.ui.front_door_requests)
}

/// Each row's minus asks first and picks nothing; Remove in the question takes that account off
/// the world, and Cancel leaves it.
#[test]
fn an_account_is_removed_from_its_row_after_a_question() {
    let mut h = at_world_list(view(vec![kept("admin", true), kept("alt", true)]));
    let open = control(&h, worlds::KEPT_ACCOUNTS).unwrap();
    click(&mut h, open);
    let remove = control(&h, "remove alt").expect("alt's minus");
    let row = control(&h, "account alt").unwrap();
    assert!(
        remove.x > row.x + row.w / 2.0 && remove.right() <= row.right() && remove.y >= row.y,
        "the minus stands at the row's right end"
    );
    assert!(
        (remove.w - remove.h).abs() < 0.01 && remove.bottom() <= row.bottom(),
        "the minus is a small square inside its row"
    );
    assert!(click(&mut h, remove).is_empty(), "the question comes first");
    assert!(control(&h, "account alt").is_none(), "the list is closed");
    assert!(
        control(&h, worlds::KEPT_ACCOUNTS).is_some(),
        "the sign-in stands under the question"
    );
    assert!(key(&mut h, vk::ESCAPE).is_empty(), "Cancel removes nothing");
    let log_in = control(&h, "Log In").unwrap();
    assert_eq!(
        signed_in_as(&click(&mut h, log_in)).0,
        "admin",
        "pressing the minus picked nothing"
    );
    let open = control(&h, worlds::KEPT_ACCOUNTS).unwrap();
    click(&mut h, open);
    let remove = control(&h, "remove alt").unwrap();
    click(&mut h, remove);
    let asked = key(&mut h, vk::ENTER);
    assert_eq!(
        asked,
        [FrontDoorRequest::RemoveAccount {
            slug: "local".into(),
            account: "alt".into(),
        }]
    );
}

#[test]
fn the_remove_question_follows_the_text_rules() {
    let line = worlds::remove_account_text("alt");
    assert_eq!(line, "Remove \"alt\" and its saved password from Pyreal?");
    assert!(breaks_text_rules(&line).is_none(), "{line:?}");
}

fn type_in(h: &mut Harness, text: &str) {
    h.input.chars = text.chars().collect();
    h.frame(&GameState::default());
    h.frame(&GameState::default());
}

fn listed(h: &Harness) -> bool {
    control(h, "account alt").is_some()
}

fn signed_in_as_now(h: &mut Harness) -> (String, String, bool) {
    let log_in = control(h, "Log In").unwrap();
    signed_in_as(&click(h, log_in))
}

/// The arrow opens the list and shuts it again, and a click in the box's text shuts it and
/// leaves the text to edit.
#[test]
fn the_arrow_opens_and_shuts_the_account_list() {
    let mut h = at_world_list(view(vec![kept("admin", true), kept("alt", true)]));
    let open = control(&h, worlds::KEPT_ACCOUNTS).unwrap();
    assert!(click(&mut h, open).is_empty());
    assert!(listed(&h), "the arrow opens the list");
    assert!(click(&mut h, open).is_empty());
    assert!(!listed(&h), "the arrow shuts it");
    click(&mut h, open);
    let account = control(&h, "Account").unwrap();
    click(
        &mut h,
        Rect::new(account.x, account.y, account.w / 2.0, account.h),
    );
    assert!(!listed(&h), "a click in the text shuts it");
    type_in(&mut h, "2");
    assert_eq!(
        signed_in_as_now(&mut h).0,
        "admin2",
        "the click left the text to edit"
    );
}

/// With the box's keyboard, Down opens the list on the account in the box, Down and Up move
/// along it, and Enter picks, filling the account and its kept password.
#[test]
fn down_opens_the_account_list_and_the_arrow_keys_and_enter_pick() {
    let mut h = at_world_list(view(vec![
        kept("admin", false),
        kept("alt", true),
        kept("wren", false),
    ]));
    let account = control(&h, "Account").unwrap();
    click(
        &mut h,
        Rect::new(account.x, account.y, account.w / 2.0, account.h),
    );
    assert!(!listed(&h));
    assert!(key(&mut h, vk::DOWN).is_empty());
    assert!(listed(&h), "Down opens the list");
    // admin is marked: Down twice goes to wren, Up back to alt.
    key(&mut h, vk::DOWN);
    key(&mut h, vk::DOWN);
    key(&mut h, vk::UP);
    assert!(
        key(&mut h, vk::ENTER).is_empty(),
        "Enter in the list picks, it does not sign in"
    );
    assert!(!listed(&h), "a pick shuts the list");
    assert_eq!(
        signed_in_as_now(&mut h),
        ("alt".into(), String::new(), true),
        "alt and its kept password"
    );
}

/// Escape shuts the list and picks nothing, and the box still takes typing after it.
#[test]
fn escape_shuts_the_account_list_and_typing_still_works() {
    let mut h = at_world_list(view(vec![kept("admin", true), kept("alt", true)]));
    let open = control(&h, worlds::KEPT_ACCOUNTS).unwrap();
    click(&mut h, open);
    key(&mut h, vk::DOWN);
    assert!(key(&mut h, vk::ESCAPE).is_empty());
    assert!(!listed(&h), "Escape shuts the list");
    type_in(&mut h, "x");
    assert_eq!(
        signed_in_as_now(&mut h).0,
        "adminx",
        "nothing picked, and the arrow gave the box the keyboard"
    );
}

/// Typing with the list open marks the first account starting with the text, which Enter picks;
/// a new name marks none, so Enter shuts the list and keeps it, and Enter again signs in.
#[test]
fn typing_with_the_account_list_open_marks_a_match_or_keeps_a_new_name() {
    let accounts = vec![kept("admin", false), kept("alt", true), kept("Wren", true)];
    let mut h = at_world_list(view(accounts.clone()));
    let open = control(&h, worlds::KEPT_ACCOUNTS).unwrap();
    click(&mut h, open);
    for _ in 0.."admin".len() {
        key(&mut h, vk::BACK);
    }
    type_in(&mut h, "w");
    assert!(listed(&h), "typing leaves the list open");
    key(&mut h, vk::ENTER);
    assert!(!listed(&h));
    assert_eq!(
        signed_in_as_now(&mut h),
        ("Wren".into(), String::new(), true),
        "the match picked, its name as kept"
    );
    let mut h = at_world_list(view(accounts));
    let open = control(&h, worlds::KEPT_ACCOUNTS).unwrap();
    click(&mut h, open);
    for _ in 0.."admin".len() {
        key(&mut h, vk::BACK);
    }
    type_in(&mut h, "zed");
    assert!(
        key(&mut h, vk::ENTER).is_empty(),
        "Enter shuts the list first"
    );
    assert!(!listed(&h));
    let asked = key(&mut h, vk::ENTER);
    assert_eq!(signed_in_as(&asked).0, "zed", "the new name signs in");
}

/// Move Up and Move Down are named over the list of servers under them.
#[test]
fn a_server_s_move_buttons_are_named_over_the_list() {
    let mut v = view(vec![kept("admin", true)]);
    for name in ["first", "last"] {
        let mut w = v.worlds[0].clone();
        w.slug = name.into();
        w.name = name.into();
        v.worlds.insert(if name == "first" { 0 } else { 2 }, w);
    }
    let mut h = at_world_list(v);
    let arrows: Vec<Rect> = h
        .input
        .nav
        .last
        .targets
        .iter()
        .map(|t| t.rect)
        .filter(|r| (r.w - 28.0).abs() < 0.5 && (r.h - 28.0).abs() < 0.5)
        // The list's own, not the sign-in's on the right.
        .filter(|r| r.right() < h.screen.0 / 2.0)
        .collect();
    assert_eq!(arrows.len(), 2, "{arrows:?}");
    for r in arrows {
        h.move_to(r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.frame(&GameState::default());
        h.tooltip_over_all(&format!("{r:?}"));
    }
}
