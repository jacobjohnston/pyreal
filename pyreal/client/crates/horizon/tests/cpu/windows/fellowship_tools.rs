//! DreamWeave's fellowship tools in the Fellowship window: the finder read from `/fship list`,
//! the leader's tools, the server's own limit and the leech prevention notice. Other servers
//! have none of them.

use pyreal_client_contract::view::{FellowEntry, FellowshipView};
use pyreal_client_contract::UiRequest;
use pyreal_horizon::draw::Rect;
use pyreal_horizon::ui::game::{ChatLine, GameState, Vital};
use pyreal_horizon::ui::panels::WindowId;
use pyreal_primitives::ObjectId;

use super::common::click_rect;
use crate::Harness;

const ME: ObjectId = ObjectId(0x5000_0001);

pub(crate) fn on(server: Option<&str>) -> GameState {
    GameState {
        in_world: true,
        connected: true,
        name: "Tester".into(),
        address: "play.example:9000".into(),
        server_id: server.map(Into::into),
        player_id: Some(ME),
        era: Some(pyreal_primitives::EraFeatures::ALL),
        ..GameState::default()
    }
}

/// A sharing fellowship of `count` led by `leader`, each with the share `count` gives on the
/// server.
pub(crate) fn fellowship(state: &GameState, count: u32, leader: ObjectId) -> FellowshipView {
    let rules = state.server_facts().fellowship;
    let share = f64::from(rules.even_share(count as usize));
    #[allow(clippy::cast_possible_truncation)]
    let (xp_percent, xp_permille) = ((share * 100.0) as i32, (share * 1000.0).round() as i32);
    const NAMES: [&str; 20] = [
        "Tester",
        "Aldren",
        "Brannoc",
        "Corvin",
        "Isolde",
        "Mirelle",
        "Seraphine",
        "Torvald",
        "Wynna",
        "Ashe",
        "Bryn",
        "Caddoc",
        "Delia",
        "Eadric",
        "Fenna",
        "Garrick",
        "Hale",
        "Ilse",
        "Joren",
        "Kestrel",
    ];
    FellowshipView {
        name: "Marsh Runners".into(),
        leader,
        share_xp: true,
        even_xp_split: true,
        members: (0..count)
            .map(|i| FellowEntry {
                id: ObjectId(ME.0 + i),
                name: NAMES
                    .get(i as usize)
                    .map_or_else(|| format!("Fellow {}", i + 1), |n| (*n).to_owned()),
                level: 275 + i * 7,
                xp_percent,
                xp_permille,
                current_health: 300 - i * 5,
                max_health: 300,
                current_stamina: 400 - i * 5,
                max_stamina: 400,
                current_mana: 200 + i * 10,
                max_mana: 400,
            })
            .collect(),
        ..FellowshipView::default()
    }
}

fn opened(state: &GameState) -> Harness {
    opened_in(Harness::with_built_in_art(), state)
}

fn opened_in(mut h: Harness, state: &GameState) -> Harness {
    h.frame(state);
    h.ui.windows.open(WindowId::Social, 0.0);
    for _ in 0..3 {
        h.frame(state);
    }
    h
}

fn says(h: &mut Harness, state: &GameState, chat_type: u8, text: &str) {
    let mut heard = state.clone();
    heard.new_chat = vec![ChatLine {
        chat_type,
        text: text.into(),
        window: 0,
    }];
    h.frame(&heard);
    h.frame(state);
}

fn control(h: &Harness, label: &str) -> Option<Rect> {
    let drawn = &h.ui.windows.fellowship_tools.drawn;
    drawn
        .controls
        .iter()
        .find(|(l, _)| l == label)
        .map(|(_, r)| *r)
}

/// The chat lines a press on the control `label` sent.
fn pressed(h: &mut Harness, state: &GameState, label: &str) -> Vec<String> {
    let r = control(h, label).unwrap_or_else(|| panic!("no {label:?}"));
    click_rect(h, state, r)
        .into_iter()
        .filter_map(|r| match r {
            UiRequest::ChatLineOnBehalf { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// The server's own number, from its `/fship list` reply, is the limit once heard.
#[test]
fn the_limit_the_server_states_replaces_the_known_twenty() {
    let mut state = on(Some("dreamweave"));
    state.fellowship_view = Some(fellowship(&state, 20, ME));
    let mut h = opened(&state);
    assert_eq!(h.ui.windows.fellowship_tools.limit, None);
    says(
        &mut h,
        &state,
        0,
        "Joinable fellowships:\n-- Elsewhere --\n  Dawn - leader Cole, 4/25 member(s)",
    );
    assert_eq!(h.ui.windows.fellowship_tools.limit, Some(25));
    // Another server's line of the same words changes nothing there.
    let mut state = on(None);
    state.fellowship_view = Some(fellowship(&state, 9, ME));
    let mut h = opened(&state);
    says(
        &mut h,
        &state,
        0,
        "Joinable fellowships:\n  Dawn - leader Cole, 4/25 member(s)",
    );
    assert_eq!(h.ui.windows.fellowship_tools.limit, None);
    assert!(h.ui.windows.fellowship_tools.listed.is_none());
}

#[test]
fn the_finder_lists_what_fship_list_answers_and_joins_the_chosen_fellowship() {
    let state = on(Some("dreamweave"));
    let mut h = opened(&state);
    let texts = |h: &Harness| h.ui.windows.fellowship_tools.drawn.texts.clone();
    assert!(texts(&h).contains(&"Select Refresh to list the fellowships you can join.".into()));
    assert_eq!(pressed(&mut h, &state, "Refresh"), ["/fship list"]);
    assert!(
        pressed(&mut h, &state, "Refresh").is_empty(),
        "it rests after a press"
    );
    assert!(pressed(&mut h, &state, "Join").is_empty(), "nothing chosen");
    says(
        &mut h,
        &state,
        0,
        "Joinable fellowships:\n-- On your landblock --\n  Marsh Runners - leader Alder Fenn, \
         7/20 member(s) (3 here)\n-- Elsewhere --\n  Night Crew [password] - leader Bram, 2/20 \
         member(s)\n  Full House - leader Cole, 20/20 member(s)",
    );
    let shown = texts(&h);
    for row in [
        "Marsh Runners | Led by Alder Fenn  ·  7 of 20  ·  3 nearby",
        "Night Crew | Led by Bram  ·  2 of 20  ·  Password",
        "Full House | Led by Cole  ·  20 of 20",
        "Listed just now",
    ] {
        assert!(shown.iter().any(|t| t == row), "{row}: {shown:?}");
    }
    let choose = |h: &mut Harness, name: &str| {
        let r = control(h, name).expect("its row");
        click_rect(h, &state, r);
    };
    choose(&mut h, "Marsh Runners");
    assert_eq!(pressed(&mut h, &state, "Join"), ["/fship join Alder Fenn"]);
    choose(&mut h, "Full House");
    assert!(pressed(&mut h, &state, "Join").is_empty(), "it is full");
    // A closed one joins with its password, typed beside the button.
    choose(&mut h, "Night Crew");
    assert!(pressed(&mut h, &state, "Join").is_empty(), "no password");
    let field = control(&h, "Password").expect("the password box");
    click_rect(&mut h, &state, field);
    h.input.chars = "heron".chars().collect();
    h.frame(&state);
    assert_eq!(pressed(&mut h, &state, "Join"), ["/fship join Bram heron"]);
}

#[test]
fn another_server_has_no_finder_and_no_strip() {
    let state = on(None);
    let mut h = opened(&state);
    says(
        &mut h,
        &state,
        0,
        "Joinable fellowships:\n  Dawn - leader Cole, 4/20 member(s)",
    );
    assert!(control(&h, "Refresh").is_none());
    let mut led = on(None);
    led.fellowship_view = Some(fellowship(&led, 3, ME));
    let h = opened(&led);
    assert!(control(&h, "Invite Nearby").is_none());
}

#[test]
fn the_leader_has_invite_nearby_leech_prevention_and_the_join_password() {
    let mut state = on(Some("dreamweave"));
    state.fellowship_view = Some(fellowship(&state, 3, ME));
    let mut h = opened(&state);
    assert_eq!(
        pressed(&mut h, &state, "Invite Nearby"),
        ["/fship addlandblock"]
    );
    assert!(
        pressed(&mut h, &state, "Invite Nearby").is_empty(),
        "the server makes it wait"
    );
    // The switch follows what the server says of it.
    assert_eq!(
        pressed(&mut h, &state, "Leech Prevention"),
        ["/fship noleech on"]
    );
    says(
        &mut h,
        &state,
        19,
        "Leech management enabled: members who do not contribute XP to the fellowship for over \
         20 minute(s) will be removed and locked out for 60 minute(s).",
    );
    assert_eq!(
        pressed(&mut h, &state, "Leech Prevention"),
        ["/fship noleech off"]
    );
    // The password: its box opens, takes one word, and shuts on Set.
    assert!(pressed(&mut h, &state, "Join Password").is_empty());
    h.frame(&state);
    assert!(pressed(&mut h, &state, "Set").is_empty(), "nothing typed");
    let field = control(&h, "Join Password").expect("the box");
    click_rect(&mut h, &state, field);
    h.input.chars = "heron".chars().collect();
    h.frame(&state);
    assert_eq!(pressed(&mut h, &state, "Set"), ["/fship password heron"]);
    h.frame(&state);
    assert!(control(&h, "Set").is_none(), "the box shut");
    assert!(pressed(&mut h, &state, "Join Password").is_empty());
    h.frame(&state);
    assert_eq!(pressed(&mut h, &state, "Remove"), ["/fship password off"]);
}

/// A member has Invite Nearby in an open fellowship, and nothing in a closed one.
#[test]
fn a_member_who_does_not_lead_has_invite_nearby_only_in_an_open_fellowship() {
    let mut state = on(Some("dreamweave"));
    let mut f = fellowship(&state, 3, ObjectId(ME.0 + 1));
    state.fellowship_view = Some(f.clone());
    let h = opened(&state);
    assert!(control(&h, "Invite Nearby").is_none());
    f.open_fellow = true;
    state.fellowship_view = Some(f);
    let h = opened(&state);
    assert!(control(&h, "Invite Nearby").is_some());
    assert!(control(&h, "Leech Prevention").is_none());
    assert!(control(&h, "Join Password").is_none());
}

#[test]
fn a_leech_prevention_warning_comes_up_as_a_notice_on_dreamweave() {
    let warning = "Fellowship inactivity warning: contribute XP to the fellowship within 5 \
                   minute(s) or you will be removed for inactivity.";
    let told = "Add experience to the fellowship within 5 minutes to stay in it.";
    let notices = |h: &Harness| h.ui.hud.notices().map(str::to_owned).collect::<Vec<_>>();
    let state = on(Some("dreamweave"));
    let mut h = Harness::with_built_in_art();
    h.frame(&state);
    says(&mut h, &state, 19, warning);
    assert_eq!(notices(&h), [told]);
    // It stays up longer than the game's own feedback does.
    for _ in 0..(60 * 8) {
        h.frame(&state);
    }
    assert_eq!(notices(&h), [told]);
    for _ in 0..(60 * 3) {
        h.frame(&state);
    }
    assert!(notices(&h).is_empty());
    // A fellow saying the same words raises nothing, and nor does another server.
    says(
        &mut h,
        &state,
        19,
        &format!("[Fellowship] Cole says, \"{warning}\""),
    );
    assert!(notices(&h).is_empty());
    let elsewhere = on(None);
    let mut h = Harness::with_built_in_art();
    h.frame(&elsewhere);
    says(&mut h, &elsewhere, 19, warning);
    assert!(notices(&h).is_empty());
}

/// The tools' words keep the interface's text rules.
#[test]
fn the_tools_words_keep_the_text_rules() {
    use pyreal_horizon::ui::panels::fellowship_tools::{removed_notice, warning_notice};
    let mut state = on(Some("dreamweave"));
    let mut h = opened(&state);
    says(
        &mut h,
        &state,
        0,
        "Joinable fellowships:\n  Dawn [password] - leader Cole, 4/20 member(s) (1 here)",
    );
    let mut said = h.ui.windows.fellowship_tools.drawn.texts.clone();
    state.fellowship_view = Some(fellowship(&state, 3, ME));
    h.frame(&state);
    h.frame(&state);
    let drawn = &h.ui.windows.fellowship_tools.drawn;
    said.extend(drawn.controls.iter().map(|(l, _)| l.clone()));
    said.extend([
        warning_notice(Some(1)),
        warning_notice(None),
        removed_notice(Some(60)),
        removed_notice(None),
    ]);
    for text in said.iter().filter(|t| !t.starts_with("Dawn |")) {
        assert_eq!(super::common::breaks_text_rules(text), None, "{text}");
    }
}

/// Not a claim: an instrument that draws the Fellowship window on DreamWeave into
/// `<PYREAL_UI_SHOTS>/`: fourteen and twenty members with the leader's tools
/// (`fellowship-14.png`, `fellowship-20.png`), the password box open (`fellowship-password.png`),
/// the finder (`fellowship-finder.png`) and a leech prevention notice (`fellowship-notice.png`).
#[test]
#[ignore = "an instrument: set PYREAL_UI_SHOTS to a folder"]
fn draw_dreamweave_s_fellowship_window_for_a_person_to_look_at() {
    let Some(dir) = std::env::var_os("PYREAL_UI_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the pictures' folder");
    let art = std::sync::Arc::new(pyreal_horizon::art::Art::new(std::sync::Arc::new(
        pyreal_horizon::pieces::Pieces::built_in(),
    )));
    pyreal_client_contract::options::store::init();
    // The pictures are drawn with the art the interface was given.
    let opened = |state: &GameState| {
        let h = Harness {
            ui: pyreal_horizon::ui::HorizonUi::new(std::sync::Arc::clone(&art), Default::default()),
            list: pyreal_horizon::draw::DrawList::default(),
            input: pyreal_horizon::ui::input::InputFrame::default(),
            screen: (1920.0, 1080.0),
        };
        opened_in(h, state)
    };
    let window = |h: &Harness| {
        h.ui.windows
            .rects(1.0)
            .into_iter()
            .find(|(w, _)| *w == WindowId::Social)
            .map(|(_, r)| r)
            .expect("the window is open")
    };
    let settle = |h: &mut Harness, state: &GameState| {
        for _ in 0..30 {
            h.frame(state);
        }
    };
    let shot = |h: &Harness, name: &str, part: Option<Rect>| {
        crate::ui_shots::write_part(&dir.join(name), h, &art, part);
    };
    let mut state = on(Some("dreamweave"));
    for count in [14, 20] {
        state.fellowship_view = Some(fellowship(&state, count, ME));
        let mut h = opened(&state);
        says(&mut h, &state, 19, "Leech management enabled: members");
        settle(&mut h, &state);
        shot(&h, &format!("fellowship-{count}.png"), Some(window(&h)));
        if count == 14 {
            shot(&h, "fellowship-14-screen.png", None);
            pressed(&mut h, &state, "Join Password");
            settle(&mut h, &state);
            shot(&h, "fellowship-password.png", Some(window(&h)));
        }
    }
    for (server, count) in [
        ("infinite-leaftide", 12),
        ("infinite-leaftide", 30),
        ("conquest", 14),
        ("hollowtide", 9),
    ] {
        let mut there = on(Some(server));
        let view = fellowship(&there, count, ME);
        there.fellowship = view
            .members
            .iter()
            .map(|m| {
                let part = |current, max| Vital { current, max };
                (
                    m.name.clone(),
                    part(m.current_health, m.max_health),
                    part(m.current_stamina, m.max_stamina),
                    part(m.current_mana, m.max_mana),
                    m.id == ME,
                )
            })
            .collect();
        there.fellowship_view = Some(view);
        let mut h = opened(&there);
        settle(&mut h, &there);
        shot(&h, &format!("{server}-{count}-screen.png"), None);
        shot(
            &h,
            &format!("{server}-{count}-window.png"),
            Some(window(&h)),
        );
    }
    state.fellowship_view = None;
    let mut h = opened(&state);
    says(
        &mut h,
        &state,
        0,
        "Joinable fellowships:\n-- On your landblock --\n  Marsh Runners - leader Alder Fenn, \
         7/20 member(s) (3 here)\n-- Elsewhere --\n  Night Crew [password] - leader Bram, 2/20 \
         member(s)\n  Full House - leader Cole, 20/20 member(s)\n  The Long Walk Home From \
         Fort Tethana Again - leader Seraphine Vale, 11/20 member(s)\n  Dawn - leader Ilse, \
         1/20 member(s)",
    );
    let row = control(&h, "Night Crew").expect("its row");
    click_rect(&mut h, &state, row);
    settle(&mut h, &state);
    shot(&h, "fellowship-finder.png", Some(window(&h)));
    says(
        &mut h,
        &state,
        19,
        "Fellowship inactivity warning: contribute XP to the fellowship within 5 minute(s) or \
         you will be removed for inactivity.",
    );
    shot(
        &h,
        "fellowship-notice.png",
        Some(Rect::new(360.0, 100.0, 1200.0, 120.0)),
    );
}
