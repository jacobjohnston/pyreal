//! Play Several in the front door: opened from its button above the sign-in, with or without a
//! world selected, its characters ticked and played in the order ticked, each held one and each
//! limited world saying why, the switch for every client, and the Clients list under it with one,
//! four and a refused client, each button asking for its own client.

use pyreal_horizon::clients::{ClientRow, ClientsRequest, ClientsView};
use pyreal_horizon::draw::Rect;
use pyreal_horizon::front_door::{
    CharacterRow, DatsView, FrontDoorRequest, FrontDoorView, SeveralView, WorldRow,
};
use pyreal_horizon::ui::game::GameState;
use pyreal_horizon::ui::worlds;

use crate::windows as panels;
use crate::Harness;
use panels::common::breaks_text_rules;

fn character(world: &str, account: &str, name: &str, note: Option<&str>) -> CharacterRow {
    CharacterRow {
        world_slug: world.to_lowercase(),
        world: world.into(),
        account: account.into(),
        name: name.into(),
        note: note.map(str::to_owned),
        world_in_use: false,
    }
}

/// A client row as the host builds it.
pub(crate) fn row(pid: u32, name: &str, doing: &str) -> ClientRow {
    ClientRow {
        pid,
        character: name.into(),
        world: "Leafcull".into(),
        doing: doing.into(),
        cpu: Some(0.31),
        memory: Some(1_400 << 20),
        power: Some(4.2),
        signed_in: true,
        ..ClientRow::default()
    }
}

/// Four clients: this one playing, a buff bot in Low-Power, a fighter, and one the server's own
/// limit refused.
pub(crate) fn four() -> ClientsView {
    ClientsView {
        rows: vec![
            ClientRow {
                this_client: true,
                ..row(101, "Aldric", "Playing")
            },
            ClientRow {
                low_power: true,
                cpu: Some(0.02),
                memory: Some(610 << 20),
                power: Some(0.03),
                ..row(102, "Mira", "Auto-Buff")
            },
            ClientRow {
                power_estimated: true,
                ..row(103, "Borin", "Auto-Combat")
            },
            ClientRow {
                refused: Some(
                    "Login failed. The server reported that it is full. The limit on simultaneous logins from this IP address may have been reached."
                        .into(),
                ),
                signed_in: false,
                cpu: None,
                memory: None,
                power: None,
                ..row(104, "Kaelis", "")
            },
        ],
        background_low_power: false,
    }
}

pub(crate) fn view(characters: Vec<CharacterRow>, clients: ClientsView) -> FrontDoorView {
    FrontDoorView {
        worlds: vec![WorldRow {
            slug: "leafcull".into(),
            name: "Leafcull".into(),
            host: "127.0.0.1".into(),
            port: 9000,
            account: Some("acct".into()),
            password_saved: true,
            ..WorldRow::default()
        }],
        last_world: Some("leafcull".into()),
        dats: DatsView {
            folder: Some("/dats".into()),
            ready: true,
            ..DatsView::default()
        },
        characters,
        clients,
        ..FrontDoorView::default()
    }
}

fn control(h: &Harness, name: &str) -> Rect {
    h.ui.worlds
        .several_drawn
        .controls
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no {name:?} in {:?}", h.ui.worlds.several_drawn.controls))
        .1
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

/// The front door at the world list with `v`, then Play Several opened from its button.
pub(crate) fn at_play_several(v: FrontDoorView) -> Harness {
    let mut h = Harness::with_built_in_art();
    h.ui.front_door = Some(v);
    h.frame(&GameState::default());
    h.frame(&GameState::default());
    let open = control(&h, worlds::SEVERAL_TITLE);
    click(&mut h, open);
    assert!(
        h.ui.worlds
            .several_drawn
            .texts
            .iter()
            .any(|t| t == worlds::SEVERAL_INTRO),
        "{:?}",
        h.ui.worlds.several_drawn.texts
    );
    h
}

fn texts(h: &Harness) -> Vec<String> {
    h.ui.worlds.several_drawn.texts.clone()
}

#[test]
fn play_several_with_no_characters_says_how_they_are_kept_and_cannot_play() {
    let mut h = at_play_several(view(Vec::new(), ClientsView::default()));
    assert!(texts(&h).iter().any(|t| t == worlds::NO_CHARACTERS));
    let play = control(&h, "Play");
    assert!(
        click(&mut h, play).is_empty(),
        "nothing ticked, nothing played"
    );
    let done = control(&h, "Done");
    click(&mut h, done);
    assert!(h
        .ui
        .worlds
        .several_drawn
        .controls
        .iter()
        .any(|(n, _)| n == worlds::SEVERAL_TITLE));
}

/// The button stands above the sign-in, so it opens Play Several with no world to select.
#[test]
fn play_several_opens_with_no_world_selected() {
    let mut v = view(Vec::new(), ClientsView::default());
    v.worlds.clear();
    v.last_world = None;
    let h = at_play_several(v);
    assert!(texts(&h).iter().any(|t| t == worlds::SEVERAL_TITLE));
}

#[test]
fn the_characters_ticked_are_played_in_the_order_ticked() {
    let chars = vec![
        character("Leafcull", "acct1", "Aldric", None),
        character("Leafcull", "acct2", "Mira", None),
        character("Thistledown", "acct3", "Borin", None),
    ];
    let mut h = at_play_several(view(chars.clone(), ClientsView::default()));
    for name in ["Borin", "Aldric"] {
        let tick = control(&h, &format!("select {name}"));
        click(&mut h, tick);
    }
    let play = control(&h, "Play");
    let asked = click(&mut h, play);
    assert_eq!(
        asked,
        [FrontDoorRequest::PlaySeveral {
            characters: vec![chars[2].clone(), chars[0].clone()]
        }]
    );
    // Unticked, it goes off the list played.
    let tick = control(&h, "select Borin");
    click(&mut h, tick);
    let asked = click(&mut h, play);
    assert_eq!(
        asked,
        [FrontDoorRequest::PlaySeveral {
            characters: vec![chars[0].clone()]
        }]
    );
}

/// How many rows carry `line` this frame.
fn rows_saying(h: &Harness, line: &str) -> usize {
    texts(h).iter().filter(|l| *l == line).count()
}

fn tick(h: &mut Harness, name: &str) {
    let at = control(h, &format!("select {name}"));
    click(h, at);
}

#[test]
fn the_first_ticked_character_of_a_denying_world_has_no_refusal_line() {
    let deny = "This server allows you to log in with only one character at a time.";
    let chars = vec![
        character("Levistras", "lev1", "Hamar", Some(deny)),
        character("Levistras", "lev2", "Eda", Some(deny)),
        character("Leafcull", "acct1", "Aldric", None),
    ];
    let mut h = at_play_several(view(chars.clone(), ClientsView::default()));
    // Nothing ticked there yet: whichever is ticked first plays, so no row says it is held.
    assert_eq!(rows_saying(&h, deny), 0, "{:?}", texts(&h));
    // Eda ticked first plays; Hamar, below it, would be held and says so.
    tick(&mut h, "Eda");
    assert_eq!(rows_saying(&h, deny), 1);
    let rows = h.ui.front_door.clone().unwrap().characters;
    assert!(
        !rows[1].held_by_world(&[chars[1].clone()]),
        "the first ticked plays"
    );
    assert!(rows[0].held_by_world(&[chars[1].clone()]));
    // Both ticked, Eda first: only Hamar carries the line.
    tick(&mut h, "Hamar");
    assert_eq!(rows_saying(&h, deny), 1);
    let ticked = [chars[1].clone(), chars[0].clone()];
    assert!(!chars[1].held_by_world(&ticked));
    assert!(chars[0].held_by_world(&ticked));
    // Another world's characters never carry it.
    assert!(!chars[2].held_by_world(&ticked));
}

#[test]
fn a_denying_world_with_a_client_already_on_it_marks_every_character() {
    let deny = "This server allows you to log in with only one character at a time.";
    let busy = |name: &str| CharacterRow {
        world_in_use: true,
        ..character("Levistras", name, name, Some(deny))
    };
    let h = at_play_several(view(
        vec![busy("Hamar"), busy("Eda")],
        ClientsView::default(),
    ));
    assert_eq!(rows_saying(&h, deny), 2);
}

#[test]
fn the_held_ones_say_why_under_play() {
    let deny = "This server allows you to log in with only one character at a time.";
    let mut v = view(
        vec![
            character("Leafcull", "acct1", "Aldric", Some(deny)),
            character("Leafcull", "acct2", "Mira", Some(deny)),
        ],
        ClientsView::default(),
    );
    v.several = SeveralView {
        checking: false,
        starting: Vec::new(),
        held: vec![("Mira".into(), deny.into())],
    };
    let h = at_play_several(v);
    assert!(texts(&h).iter().any(|l| l == &format!("Mira: {deny}")));
}

#[test]
fn while_the_worlds_are_checked_and_clients_start_play_waits_and_says_so() {
    let chars = vec![character("Leafcull", "acct1", "Aldric", None)];
    let mut v = view(chars, ClientsView::default());
    v.several.checking = true;
    let mut h = at_play_several(v.clone());
    let tick = control(&h, "select Aldric");
    click(&mut h, tick);
    assert!(texts(&h).iter().any(|t| t == worlds::CHECKING));
    let play = control(&h, "Play");
    assert!(click(&mut h, play).is_empty(), "Play waits for the check");
    v.several = SeveralView {
        checking: false,
        starting: vec!["Mira".into(), "Borin".into(), "Kaelis".into()],
        held: Vec::new(),
    };
    h.ui.front_door = Some(v);
    h.frame(&GameState::default());
    assert!(texts(&h)
        .iter()
        .any(|t| t == "Starting Mira, Borin and Kaelis, a few seconds apart."));
    assert!(click(&mut h, play).is_empty(), "Play waits for the starts");
    assert_eq!(
        worlds::starting_line(&["Aldric".into()]).as_deref(),
        Some("Starting Aldric.")
    );
}

#[test]
fn the_clients_list_shows_one_client_and_four_and_each_button_asks_for_its_own() {
    let one = ClientsView {
        rows: vec![ClientRow {
            this_client: true,
            character: String::new(),
            doing: String::new(),
            signed_in: false,
            ..row(7, "", "")
        }],
        background_low_power: false,
    };
    let h = at_play_several(view(Vec::new(), one));
    assert!(texts(&h)
        .iter()
        .any(|t| t == "At the server list (this window)"));

    let mut h = at_play_several(view(Vec::new(), four()));
    let t = texts(&h);
    for want in [
        "Aldric (this window)",
        "Playing",
        "31%",
        "1.4 GB",
        "High",
        "Auto-Buff. Low-Power",
        "2%",
        "610 MB",
        "Very low",
        "High, estimated",
        "Login failed. The server reported that it is full. The limit on simultaneous logins from this IP address may have been reached.",
        "Retry",
    ] {
        assert!(t.iter().any(|l| l == want), "{want:?} not in {t:?}");
    }
    for (name, want) in [
        ("Show 103", ClientsRequest::Show(103)),
        ("Low-Power 103", ClientsRequest::LowPower(103)),
        ("Log Out 102", ClientsRequest::LogOut(102)),
        ("Retry 104", ClientsRequest::Retry(104)),
        ("Log Out All", ClientsRequest::LogOutAll),
        ("switch", ClientsRequest::BackgroundLowPower(true)),
    ] {
        let at = control(&h, name);
        assert_eq!(
            click(&mut h, at),
            [FrontDoorRequest::Clients(want)],
            "{name}"
        );
    }
    // A client in Low-Power has no Low-Power to press; a refused one no Show or Log Out.
    let low = control(&h, "Low-Power 102");
    assert!(click(&mut h, low).is_empty());
    assert!(!h
        .ui
        .worlds
        .several_drawn
        .controls
        .iter()
        .any(|(n, _)| n == "Show 104" || n == "Log Out 104"));
}

#[test]
fn every_line_of_play_several_follows_the_text_rules() {
    let deny = "This server allows you to log in with only one character at a time.";
    let mut v = view(
        vec![character("Leafcull", "acct1", "Aldric", Some(deny))],
        four(),
    );
    v.several = SeveralView {
        checking: false,
        starting: vec!["Mira".into(), "Borin".into()],
        held: vec![(
            "Kaelis".into(),
            "You can log in with only one character per account at a time.".into(),
        )],
    };
    let h = at_play_several(v);
    let mut all = texts(&h);
    all.extend([
        worlds::CHECKING.to_owned(),
        worlds::NO_CHARACTERS.to_owned(),
        pyreal_horizon::ui::clients::LOW_POWER_TIP.to_owned(),
    ]);
    // A figure reads as a figure ("31%", "1.4 GB"), as the mockup shows it; names, notes and
    // buttons name no unit.
    let figure = |l: &str| l.ends_with('%') || l.ends_with(" MB") || l.ends_with(" GB");
    for line in all.iter().filter(|l| !figure(l)) {
        assert!(breaks_text_rules(line).is_none(), "{line:?}");
    }
}

/// While every world's characters are of one account, Play Several says how to add another
/// account's; a world with characters of two accounts needs no such line.
#[test]
fn characters_of_one_account_say_how_to_add_another() {
    let one = vec![
        character("Leafcull", "admin", "Aldric", None),
        character("Leafcull", "admin", "Mira", None),
    ];
    let h = at_play_several(view(one.clone(), ClientsView::default()));
    assert!(texts(&h).iter().any(|t| t == worlds::ONE_ACCOUNT));
    let mut two = one;
    two.push(character("Leafcull", "alt", "Borin", None));
    let h = at_play_several(view(two, ClientsView::default()));
    assert!(!texts(&h).iter().any(|t| t == worlds::ONE_ACCOUNT));
    let h = at_play_several(view(Vec::new(), ClientsView::default()));
    assert!(!texts(&h).iter().any(|t| t == worlds::ONE_ACCOUNT));
}

/// Low-Power's tooltip on a client's row stands over the rows drawn after it and past the list.
#[test]
fn low_power_s_tooltip_is_whole_and_over_the_rows_under_it() {
    let clients = ClientsView {
        rows: (0..4)
            .map(|i| row(201 + i, &format!("Mira {i}"), "Playing"))
            .collect(),
        background_low_power: false,
    };
    let mut h = at_play_several(view(Vec::new(), clients));
    for pid in 201..205 {
        let at = control(&h, &format!("Low-Power {pid}"));
        h.move_to(at.x + at.w / 2.0, at.y + at.h / 2.0);
        h.frame(&GameState::default());
        h.tooltip_over_all(&format!("Low-Power {pid}"));
    }
}
