//! The world list's sign-in with several accounts kept for one world: the list of them beside the
//! Account box, a pick signing in as that account with its kept password, a press off the list
//! closing it, a row's minus asking before it takes the account off, and no list for a world
//! with no account kept.

use pyreal_horizon::draw::Rect;
use pyreal_horizon::front_door::{
    DatsView, FrontDoorRequest, FrontDoorView, KeptAccount, WorldRow,
};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::input::vk;
use pyreal_horizon::ui::worlds;

use crate::windows as panels;
use crate::Harness;
use panels::automation::breaks_text_rules;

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
            modern: Some("/dats".into()),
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
fn each_kept_account_is_offered_beside_the_account_box_and_signs_in_with_its_password() {
    // admin's password is not kept, so Remember starts unticked and only alt's pick ticks it.
    let mut h = at_world_list(view(vec![
        kept("admin", false),
        kept("alt", true),
        kept("wren", false),
    ]));
    let open = control(&h, worlds::KEPT_ACCOUNTS).expect("the list's button");
    let account = control(&h, "Account").unwrap();
    assert!(
        open.x > account.right() && (open.y - account.y).abs() < 0.01,
        "the button stands at the Account box's end"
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
    assert_eq!(line, "Remove the account \"alt\" and its saved password?");
    assert!(breaks_text_rules(&line).is_none(), "{line:?}");
}
